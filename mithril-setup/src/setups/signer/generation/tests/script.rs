use super::helpers::*;

#[test]
fn matches_the_golden_script() {
    let script = script(&full_store());
    let golden_path = Path::new(env!("CARGO_MANIFEST_DIR")).join(GOLDEN_SCRIPT_PATH);

    if std::env::var_os("UPDATE_GOLDEN_FILES").is_some() {
        std::fs::write(&golden_path, &script).unwrap();
    }

    let golden = std::fs::read_to_string(&golden_path).unwrap();
    assert_eq!(
        golden, script,
        "The generated script differs from {GOLDEN_SCRIPT_PATH}, run the tests with UPDATE_GOLDEN_FILES=1 to update it"
    );
}

#[test]
fn has_a_valid_bash_syntax() {
    let script_path = write_script(&test_dir!(), &script(&full_store()));

    let Ok(output) = Command::new("bash").arg("-n").arg(&script_path).output() else {
        return;
    };

    assert!(
        output.status.success(),
        "bash -n failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn can_be_sourced_without_running_the_setup() {
    let script_path = write_script(&test_dir!(), &script(&full_store()));

    if let Some(output) = run_sourced(&script_path, "printf '%s' \"$NETWORK\"") {
        assert_eq!("preprod", output);
    }
}
