use super::helpers::*;

#[test]
fn sections_list_every_key_of_the_signer_schema_in_its_order() {
    let section_keys: Vec<&str> = SIGNER_SECTIONS
        .iter()
        .flat_map(|(_, variables)| keys(variables))
        .collect();
    let schema_keys: Vec<&str> = signer_schema().iter().map(|spec| spec.key).collect();

    assert_eq!(schema_keys, section_keys);
}

#[test]
fn every_key_of_the_signer_schema_is_passed_to_the_signer_or_used_by_the_script() {
    for spec in signer_schema() {
        let lists = [SIGNER_ENV_KEYS, SCRIPT_KEYS];
        assert_eq!(
            1,
            lists.iter().filter(|list| list.contains(&spec.key)).count(),
            "'{}' must be in exactly one of SIGNER_ENV_KEYS and SCRIPT_KEYS",
            spec.key
        );
    }
}
