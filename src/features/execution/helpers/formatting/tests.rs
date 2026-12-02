use super::{changed_paths, parse_changed};
use std::{
    path::Path,
    process::{ExitStatus, Output},
};

fn output(code: u32, stdout: &[u8]) -> Output {
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;
    #[cfg(windows)]
    use std::os::windows::process::ExitStatusExt;
    #[cfg(unix)]
    let code = (code << 8) as i32;
    Output {
        status: ExitStatus::from_raw(code),
        stdout: stdout.to_vec(),
        stderr: Vec::new(),
    }
}

fn records(paths: &[String]) -> Vec<u8> {
    let lines = paths
        .iter()
        .map(|path| format!("Would reformat: {path}\n"))
        .collect::<String>();
    format!("{lines}{} files would be reformatted.\n", paths.len()).into_bytes()
}

#[test]
fn ordinary_clean_and_dirty_batches_launch_once_and_keep_input_order() {
    let paths = vec!["z.gd".into(), "日本語 space/😀.gd".into(), "a.gd".into()];
    for dirty in [false, true] {
        let mut calls = 0;
        let mut emitted = 0;
        let changed = changed_paths(
            Path::new("project"),
            Path::new("tool"),
            &paths,
            |batch| {
                calls += 1;
                assert_eq!(batch, paths);
                Ok(if dirty {
                    output(1, &records(&[paths[2].clone(), paths[0].clone()]))
                } else {
                    output(0, b"3 files already formatted.\n")
                })
            },
            |_| emitted += 1,
        )
        .ok();
        assert_eq!(
            changed,
            Some(if dirty {
                vec![paths[0].clone(), paths[2].clone()]
            } else {
                vec![]
            })
        );
        assert_eq!(calls, 1);
        assert_eq!(emitted, 1);
    }
}

#[test]
fn argument_batches_find_the_final_unicode_and_quoted_path() {
    let paths: Vec<String> = (0..2000)
        .map(|index| format!("folder with spaces/日本語/😀/{index}\\\".gd"))
        .collect();
    let mut expected_batches = 0;
    assert!(
        super::batches::run(Path::new("tool"), &paths, |_| {
            expected_batches += 1;
            Ok(0)
        })
        .is_ok()
    );
    let mut calls = 0;
    let mut visited = Vec::new();
    let changed = changed_paths(
        Path::new("project"),
        Path::new("tool"),
        &paths,
        |batch| {
            calls += 1;
            visited.extend_from_slice(batch);
            Ok(if batch.contains(&paths[1999]) {
                output(1, &records(&[paths[1999].clone()]))
            } else {
                output(0, b"clean")
            })
        },
        |_| {},
    )
    .ok();
    assert_eq!(changed, Some(vec![paths[1999].clone()]));
    assert_eq!(calls, expected_batches);
    assert!(calls > 1);
    assert_eq!(visited, paths);
}

#[test]
fn malformed_or_unknown_output_bisects_without_emitting_duplicate_probes() {
    let paths = vec![
        "clean.gd".into(),
        "dirty.gd".into(),
        "also_clean.gd".into(),
        "last.gd".into(),
    ];
    for stdout in [
        b"unrecognized".to_vec(),
        vec![0xff],
        b"Would reformat: unknown.gd\n1 file would be reformatted.\n".to_vec(),
        b"Would reformat: dirty.gd\n2 files would be reformatted.\n".to_vec(),
    ] {
        let mut calls = Vec::new();
        let mut emitted = Vec::new();
        let changed = changed_paths(
            Path::new("project"),
            Path::new("tool"),
            &paths,
            |batch| {
                calls.push(batch.to_vec());
                if batch.len() > 1 && batch.contains(&paths[1]) {
                    Ok(output(1, &stdout))
                } else if batch == &paths[1..2] {
                    Ok(output(1, b"singleton dirty"))
                } else {
                    Ok(output(0, b"accepted clean"))
                }
            },
            |result| emitted.push(result.stdout.clone()),
        )
        .ok();
        assert_eq!(changed, Some(vec![paths[1].clone()]));
        assert_eq!(calls.len(), 5);
        assert_eq!(
            emitted,
            [
                b"accepted clean".to_vec(),
                b"singleton dirty".to_vec(),
                b"accepted clean".to_vec()
            ]
        );
    }
}

#[test]
fn singleton_exit_one_is_dirty_with_any_encoding_or_wording() {
    for stdout in [Vec::new(), vec![0xff], b"trusted custom output".to_vec()] {
        let paths = vec!["one.gd".into()];
        let mut calls = 0;
        let mut emitted = Vec::new();
        assert_eq!(
            changed_paths(
                Path::new("project"),
                Path::new("tool"),
                &paths,
                |_| {
                    calls += 1;
                    Ok(output(1, &stdout))
                },
                |result| emitted.push(result.stdout.clone())
            )
            .ok(),
            Some(paths)
        );
        assert_eq!(calls, 1);
        assert_eq!(emitted, [stdout]);
    }
}

#[test]
fn tool_failures_preserve_actionable_output_without_bisection() {
    let paths = vec!["one.gd".into(), "two.gd".into()];
    for code in [2, 3] {
        let mut calls = 0;
        let mut emitted = Vec::new();
        let result = changed_paths(
            Path::new("project"),
            Path::new("tool"),
            &paths,
            |_| {
                calls += 1;
                let mut result = output(code, b"partial output");
                result.stderr = b"Cannot read two.gd".to_vec();
                Ok(result)
            },
            |result| emitted.push(result.stderr.clone()),
        );
        assert!(result.is_err());
        assert_eq!(calls, 1);
        assert_eq!(emitted, [b"Cannot read two.gd".to_vec()]);
    }
    assert!(
        changed_paths(
            Path::new("project"),
            Path::new("tool"),
            &paths,
            |_| Err("cannot spawn tool".into()),
            |_| {}
        )
        .is_err()
    );
    assert_eq!(
        changed_paths(
            Path::new("project"),
            Path::new("tool"),
            &[],
            |_| Err("must not spawn".into()),
            |_| {}
        )
        .ok(),
        Some(vec![])
    );
}

#[test]
fn parser_validates_requested_paths_unique_records_and_count() {
    let paths = vec!["folder with space/😀.gd".into(), "other.gd".into()];
    let valid = b"Would reformat: C:\\project\\folder with space\\\xf0\x9f\x98\x80.gd\r\n1 file would be reformatted.\r\n";
    assert_eq!(
        parse_changed(Path::new("C:/project"), &paths, valid),
        Some(vec![paths[0].clone()])
    );
    for invalid in [
        "Would reformat: other.gd\n",
        "Would reformat: unknown.gd\n1 file would be reformatted.\n",
        "Would reformat: other.gd\nWould reformat: other.gd\n2 files would be reformatted.\n",
        "Would reformat: other.gd\n2 files would be reformatted.\n",
        "Would reformat: other.gd\n1 file would be reformatted.\n1 file would be reformatted.\n",
        "1 file would be reformatted.\nWould reformat: other.gd\n",
        "0 files would be reformatted.\n",
        "Would reformat: other.gd\n1 file would be reformatted.\nUnexpected output\n",
    ] {
        assert_eq!(
            parse_changed(Path::new("C:/project"), &paths, invalid.as_bytes()),
            None,
            "{invalid}"
        );
    }
    assert_eq!(
        parse_changed(
            Path::new("C:/project"),
            &["a.gd".into(), "./a.gd".into()],
            &records(&["a.gd".into()])
        ),
        None
    );
    assert_eq!(
        parse_changed(
            Path::new("C:/project"),
            &["line\nbreak.gd".into()],
            &records(&["line\nbreak.gd".into()])
        ),
        None
    );
}
