use super::*;

#[test]
fn relation_codec_is_closed_and_canonical() {
    for relation in Relation::ALL {
        let name = relation.name();
        assert_eq!(
            Relation::parse(name.as_str()).expect("parse"),
            Some(relation)
        );
    }
    assert!(
        Relation::parse("someone.else.v1.fact")
            .expect("foreign")
            .is_none()
    );
    assert!(Relation::parse("pisct.core.v3.future").is_err());
    for prior in [
        "pisct.core.v1.project_epoch",
        "pisct.core.v2.project_epoch",
        "pisct.core.v2.attempt",
    ] {
        assert_eq!(
            Relation::parse(prior)
                .expect_err("prior core storage family is unsupported")
                .kind(),
            ErrorKind::Unsupported,
        );
    }
}

#[test]
fn fact_codec_rejects_trailing_bytes() {
    let fact = input_fact(Relation::ProjectEpoch, tuple([Value::U64(1)]));
    assert!(decode_fact(&fact).is_ok());

    let mut bytes = fact.key().tuple().as_bytes().to_vec();
    bytes.push(0);
    let malformed = InputFact::new(
        FactKey::new(Relation::ProjectEpoch.name(), FactTuple::new(bytes)),
        None,
    );
    assert!(decode_fact(&malformed).is_err());
}
