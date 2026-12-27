mod common;

const INSERTED: &str = r#"
extern int puts(const char *);
__attribute__((constructor)) static void init(void) { puts("inserted"); }
"#;

const MAIN: &str = r#"
extern int puts(const char *);
int main(void) { puts("main"); return 0; }
"#;

#[test]
fn host_variable_inserts_a_library() {
    let Some(lib) = common::build_x86_64("insert_lib", INSERTED, &["-dynamiclib"]) else {
        return;
    };
    let Some(main) = common::build_x86_64("insert_main", MAIN, &[]) else {
        return;
    };
    let (_, out, _) =
        common::run_guest_env(&[("ROSEMARY_DYLD_INSERT_LIBRARIES", &lib)], &main, &[]);
    assert_eq!(out, "inserted\nmain\n");
}

#[test]
fn inserts_a_library_whose_path_has_spaces() {
    let Some(lib) = common::build_x86_64("insert_spaced_lib", INSERTED, &["-dynamiclib"]) else {
        return;
    };
    let Some(main) = common::build_x86_64("insert_spaced_main", MAIN, &[]) else {
        return;
    };
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("insert with spaces");
    std::fs::create_dir_all(&dir).expect("create spaced dir");
    let spaced = dir.join("insert lib.dylib");
    std::fs::copy(&lib, &spaced).expect("copy library");
    let (_, out, _) = common::run_guest_env(
        &[("ROSEMARY_DYLD_INSERT_LIBRARIES", spaced.to_str().unwrap())],
        &main,
        &[],
    );
    assert_eq!(out, "inserted\nmain\n");
}

#[test]
fn guest_variable_is_the_one_that_counts() {
    // A Mac's own dyld reads the host's spelling, and stops on a library with
    // no slice for Rosemary: see `host_dyld_keeps_its_inserted_libraries`.
    if cfg!(target_os = "macos") {
        return;
    }
    let Some(lib) = common::build_x86_64("insert_lib", INSERTED, &["-dynamiclib"]) else {
        return;
    };
    let Some(main) = common::build_x86_64("insert_main", MAIN, &[]) else {
        return;
    };
    // The host's spelling is not the guest's, so it inserts nothing.
    let (_, out, _) = common::run_guest_env(&[("DYLD_INSERT_LIBRARIES", &lib)], &main, &[]);
    assert_eq!(out, "main\n");
    let line = format!("DYLD_INSERT_LIBRARIES={lib}");
    let (_, out, _) = common::run_guest_env(&[("ROSEMARY_ENVIRON", &line)], &main, &[]);
    assert_eq!(out, "inserted\nmain\n");
}

const INSERTED_IN_GUEST: &str = r#"
extern int puts(const char *);
#ifdef __x86_64__
__attribute__((constructor)) static void init(void) { puts("inserted"); }
#endif
"#;

/// Steam's overlay is universal: the host's dyld loads its own slice into
/// Rosemary, and the guest must not get the other one as well.
#[test]
fn host_dyld_keeps_its_inserted_libraries() {
    if !cfg!(target_os = "macos") {
        return;
    }
    let universal = ["-dynamiclib", "-arch", "arm64"];
    let Some(lib) = common::build_x86_64("insert_universal_lib", INSERTED_IN_GUEST, &universal)
    else {
        return;
    };
    let Some(main) = common::build_x86_64("insert_universal_main", MAIN, &[]) else {
        return;
    };
    // Unprefixed, as Steam's games run, so the guest sees the library's path.
    let env = [
        ("DYLD_INSERT_LIBRARIES", lib.as_str()),
        ("ROSEMARY_PREFIX", "off"),
    ];
    let (status, out, err) = common::run_guest_env(&env, &main, &[]);
    assert_eq!((status, out.as_str()), (Some(0), "main\n"), "stderr: {err}");
}

const LINKED: &str = r#"
int linked_value(void) { return 7; }
"#;

const FINDS_LINKED: &str = r#"
#include <mach-o/dyld.h>
#include <string.h>
extern int puts(const char *);
__attribute__((constructor)) static void init(void) {
    for (unsigned i = 0; i < _dyld_image_count(); i++) {
        const char *name = _dyld_get_image_name(i);
        if (name && strstr(name, "insert_listed_dep") && _dyld_get_image_header(i)) {
            puts("found");
            return;
        }
    }
    puts("missing");
}
"#;

const CALLS_LINKED: &str = r#"
extern int puts(const char *);
extern int linked_value(void);
int main(void) { return linked_value() == 7 ? puts("main"), 0 : 1; }
"#;

/// A library inserted ahead of the program finds the program's own dependencies
/// in dyld's image list from its initializer, as Unity Doorstop looks for
/// UnityPlayer to hook.
#[test]
fn inserted_library_sees_the_programs_dependencies() {
    let Some(dep) = common::build_x86_64("insert_listed_dep", LINKED, &["-dynamiclib"]) else {
        return;
    };
    let Some(lib) = common::build_x86_64("insert_lister", FINDS_LINKED, &["-dynamiclib"]) else {
        return;
    };
    let Some(main) = common::build_x86_64("insert_listed_main", CALLS_LINKED, &[&dep]) else {
        return;
    };
    let (_, out, err) =
        common::run_guest_env(&[("ROSEMARY_DYLD_INSERT_LIBRARIES", &lib)], &main, &[]);
    assert_eq!(out, "found\nmain\n", "stderr: {err}");
}

const REFUSED: &str = "DYLD_INSERT_LIBRARIES ignored";

/// Builds [`MAIN`] signed with the hardened runtime, as `codesign -o runtime`
/// would, but on hosts without `codesign` too.
fn build_hardened_main(name: &str) -> Option<String> {
    const CODE_DIRECTORY_MAGIC: [u8; 4] = 0xfade_0c02_u32.to_be_bytes();
    const FLAGS_OFFSET: usize = 12;
    const CS_RUNTIME: u32 = 0x1_0000;

    let main = common::build_x86_64(name, MAIN, &["-Wl,-adhoc_codesign"])?;
    let mut bytes = std::fs::read(&main).expect("read program");
    let directory = bytes
        .windows(CODE_DIRECTORY_MAGIC.len())
        .rposition(|window| window == CODE_DIRECTORY_MAGIC)
        .expect("a code directory");
    let flags = &mut bytes[directory + FLAGS_OFFSET..][..size_of::<u32>()];
    let hardened = u32::from_be_bytes(flags.try_into().unwrap()) | CS_RUNTIME;
    flags.copy_from_slice(&hardened.to_be_bytes());
    std::fs::write(&main, bytes).expect("write program");
    Some(main)
}

#[test]
fn hardened_program_refuses_an_inserted_library() {
    let Some(lib) = common::build_x86_64("insert_refused_lib", INSERTED, &["-dynamiclib"]) else {
        return;
    };
    let Some(main) = build_hardened_main("insert_refused_main") else {
        return;
    };
    for force in [None, Some("0")] {
        let mut env = vec![("ROSEMARY_DYLD_INSERT_LIBRARIES", lib.as_str())];
        env.extend(force.map(|value| ("ROSEMARY_DYLD_INSERT_FORCE", value)));
        let (_, out, err) = common::run_guest_env(&env, &main, &[]);
        assert_eq!(out, "main\n", "stderr: {err}");
        assert!(err.contains(REFUSED), "stderr: {err}");
    }
}

#[test]
fn force_inserts_the_hosts_library_into_a_hardened_program() {
    let Some(lib) = common::build_x86_64("insert_forced_lib", INSERTED, &["-dynamiclib"]) else {
        return;
    };
    let Some(main) = build_hardened_main("insert_forced_main") else {
        return;
    };
    let env = [
        ("ROSEMARY_DYLD_INSERT_LIBRARIES", lib.as_str()),
        ("ROSEMARY_DYLD_INSERT_FORCE", "1"),
    ];
    let (_, out, err) = common::run_guest_env(&env, &main, &[]);
    assert_eq!(out, "inserted\nmain\n", "stderr: {err}");
    assert!(!err.contains(REFUSED), "stderr: {err}");
}

#[test]
fn force_still_refuses_the_guests_library() {
    let Some(host_lib) = common::build_x86_64("insert_host_lib", INSERTED, &["-dynamiclib"]) else {
        return;
    };
    let from_guest = INSERTED.replace("inserted", "guest inserted");
    let Some(guest_lib) = common::build_x86_64("insert_guest_lib", &from_guest, &["-dynamiclib"])
    else {
        return;
    };
    let Some(main) = build_hardened_main("insert_guest_forced_main") else {
        return;
    };
    // The guest naming the override itself must not help it either.
    let guest_environ = format!("DYLD_INSERT_LIBRARIES={guest_lib}\nROSEMARY_DYLD_INSERT_FORCE=1");
    let guest_only = [("ROSEMARY_ENVIRON", guest_environ.as_str())];
    let (_, out, _) = common::run_guest_env(&guest_only, &main, &[]);
    assert_eq!(out, "main\n");

    let both = [
        ("ROSEMARY_ENVIRON", guest_environ.as_str()),
        ("ROSEMARY_DYLD_INSERT_LIBRARIES", host_lib.as_str()),
        ("ROSEMARY_DYLD_INSERT_FORCE", "1"),
    ];
    let (_, out, err) = common::run_guest_env(&both, &main, &[]);
    assert_eq!(out, "inserted\nmain\n");
    // Under the native libc the guest's variable is not read at all.
    if !cfg!(target_os = "macos") {
        assert!(err.contains(REFUSED), "stderr: {err}");
    }
}
