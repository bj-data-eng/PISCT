use super::*;

fn error_codes(message: &str) -> Vec<CommitMessageViolationCode> {
    validate_commit_message(message)
        .errors()
        .iter()
        .map(CommitMessageViolation::code)
        .collect()
}

#[test]
fn normal_and_breaking_messages_expose_parsed_output() {
    let normal = validate_commit_message("fix(parser): reject empty selector");
    assert!(normal.is_valid());
    assert_eq!(normal.subject(), "fix(parser): reject empty selector");
    assert_eq!(normal.commit_type(), Some(CommitType::Fix));
    assert_eq!(normal.scope(), Some("parser"));
    assert!(!normal.breaking());
    assert!(normal.trailers().is_empty());

    let breaking = validate_commit_message(
        "feat(api)!: remove legacy parser\n\nUse Parser::new instead.\n\nBREAKING-CHANGE: migrate callers to Parser::new\nRefs: #42\n",
    );
    assert!(breaking.is_valid(), "{:?}", breaking.errors());
    assert!(breaking.breaking());
    assert_eq!(breaking.trailers().len(), 2);
    assert_eq!(
        breaking.trailers()[0].kind(),
        CommitTrailerKind::BreakingChange
    );
    assert_eq!(
        breaking.trailers()[0].value(),
        "migrate callers to Parser::new"
    );
    assert_eq!(breaking.trailers()[0].line(), 5);
    assert_eq!(breaking.trailers()[1].kind(), CommitTrailerKind::Refs);
    assert_eq!(breaking.trailers()[1].value(), "#42");
    assert_eq!(breaking.trailers()[1].line(), 6);
}

#[test]
fn all_ten_commit_types_and_kebab_digit_scopes_are_accepted() {
    for (name, kind) in [
        ("feat", CommitType::Feat),
        ("fix", CommitType::Fix),
        ("refactor", CommitType::Refactor),
        ("perf", CommitType::Perf),
        ("test", CommitType::Test),
        ("docs", CommitType::Docs),
        ("build", CommitType::Build),
        ("ci", CommitType::Ci),
        ("chore", CommitType::Chore),
    ] {
        let result = validate_commit_message(&format!("{name}(api-v2): retain valid syntax"));
        assert!(result.is_valid(), "{name}: {:?}", result.errors());
        assert_eq!(result.commit_type(), Some(kind));
    }
    let revert = validate_commit_message(&format!(
        "revert(api-v2): restore previous syntax\n\nExplain the regression.\n\nReverts: {}",
        "A".repeat(40)
    ));
    assert!(revert.is_valid(), "{:?}", revert.errors());
    assert_eq!(revert.commit_type(), Some(CommitType::Revert));
}

#[test]
fn malformed_subjects_have_typed_diagnostics() {
    for message in ["", "\n", "\n\n"] {
        assert_eq!(
            error_codes(message),
            [CommitMessageViolationCode::EmptyMessage]
        );
    }
    for message in [
        "style(parser): fix spacing",
        "fix: reject empty selector",
        "fix(Parser): reject empty selector",
        "fix(): reject empty selector",
        "fix(-parser): reject empty selector",
        "fix(parser-): reject empty selector",
        "fix(par--ser): reject empty selector",
        "fix(par_ser): reject empty selector",
        "fix(par sér): reject empty selector",
        "fix((parser)): reject empty selector",
        "fix(parser)!!: reject empty selector",
        "fix(parser):",
        "fix(parser): ",
    ] {
        assert!(
            error_codes(message).contains(&CommitMessageViolationCode::SubjectFormat),
            "{message:?}"
        );
    }
    for summary in ["Reject empty selector", "éclair", "1 change", "\tchange"] {
        assert!(
            error_codes(&format!("fix(parser): {summary}"))
                .contains(&CommitMessageViolationCode::SummaryCase)
        );
    }
    assert!(
        error_codes("fix(parser): reject empty selector.")
            .contains(&CommitMessageViolationCode::SummaryTrailingPeriod)
    );
    assert!(
        error_codes("fix(parser): reject empty selector\nbody")
            .contains(&CommitMessageViolationCode::MissingSeparator)
    );
}

#[test]
fn unicode_subject_limit_counts_scalars_and_preserves_authored_text() {
    let mut message = "docs(parser): explain ".to_owned();
    message.push_str(&"é".repeat(72 - message.chars().count()));
    let result = validate_commit_message(&message);
    assert!(result.is_valid(), "{:?}", result.errors());
    assert_eq!(result.subject(), message);
    message.push('🦀');
    assert_eq!(
        error_codes(&message),
        [CommitMessageViolationCode::SubjectTooLong]
    );
}

#[test]
fn maximum_input_bytes_are_inclusive() {
    let mut message = "fix(parser): retain the byte limit\n\n".to_owned();
    message.push_str(&"x".repeat(65_536 - message.len()));
    assert!(validate_commit_message(&message).is_valid());
    message.push('x');
    let oversized = validate_commit_message(&message);
    assert_eq!(oversized.errors().len(), 1);
    assert_eq!(
        oversized.errors()[0].code(),
        CommitMessageViolationCode::MessageTooLarge
    );
    assert_eq!(oversized.errors()[0].line(), None);
    assert!(oversized.subject().is_empty());
    assert!(oversized.commit_type().is_none());
    assert!(oversized.scope().is_none());
    assert!(oversized.trailers().is_empty());
}

#[test]
fn byte_front_door_distinguishes_encoding_failure_from_size_rejection() {
    let message = "fix(parser): read UTF-8 bytes";
    assert_eq!(
        validate_commit_message_bytes(message.as_bytes()).expect("valid UTF-8"),
        validate_commit_message(message)
    );
    assert!(validate_commit_message_bytes(&[0xff]).is_err());
    let result =
        validate_commit_message_bytes(&vec![0xff; 65_537]).expect("size limit precedes decoding");
    assert_eq!(
        result.errors()[0].code(),
        CommitMessageViolationCode::MessageTooLarge
    );
}

#[test]
fn urls_remain_body_content_and_trailer_values_are_preserved() {
    let body_url =
        validate_commit_message("docs(api): document parser\n\nhttps://example.com/parser");
    assert!(body_url.is_valid(), "{:?}", body_url.errors());
    let all_trailers = validate_commit_message(
        "fix(parser): retain authored trailers\n\nRefs:  #42 \nCloses: #7\nCo-authored-by: Name <name@example.com>\nSigned-off-by: Name <name@example.com>\nReviewed-by: Name <name@example.com>\n\n",
    );
    assert!(all_trailers.is_valid(), "{:?}", all_trailers.errors());
    assert_eq!(
        all_trailers
            .trailers()
            .iter()
            .map(CommitMessageTrailer::kind)
            .collect::<Vec<_>>(),
        [
            CommitTrailerKind::Refs,
            CommitTrailerKind::Closes,
            CommitTrailerKind::CoAuthoredBy,
            CommitTrailerKind::SignedOffBy,
            CommitTrailerKind::ReviewedBy,
        ]
    );
    assert_eq!(all_trailers.trailers()[0].value(), " #42 ");
}

#[test]
fn malformed_unknown_and_misplaced_trailers_are_rejected() {
    for trailer in [
        "Priority: high",
        "Priority_Status: high",
        "BREAKING CHANGE: migrate callers",
    ] {
        assert!(
            error_codes(&format!("fix(parser): reject unknown footer\n\n{trailer}"))
                .contains(&CommitMessageViolationCode::TrailerNotAllowed)
        );
    }
    for trailer in [
        "Refs:#42",
        "Priority:high",
        "Reverts : value",
        "Priority : high",
        " Refs: #42",
    ] {
        assert!(
            error_codes(&format!(
                "fix(parser): reject malformed footer\n\n{trailer}"
            ))
            .contains(&CommitMessageViolationCode::TrailerFormat)
        );
    }
    for trailer in ["Refs: ", "Closes:   ", "Reviewed-by: \t"] {
        assert!(
            error_codes(&format!("fix(parser): reject empty footer\n\n{trailer}"))
                .contains(&CommitMessageViolationCode::TrailerValueEmpty)
        );
    }
    assert!(
        error_codes("fix(parser): separate footer\n\nReason for change.\nRefs: #42")
            .contains(&CommitMessageViolationCode::MissingSeparator)
    );
    for trailer in [
        "Reverts: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "BREAKING-CHANGE: migrate callers",
        "Refs: #42",
    ] {
        assert!(
            error_codes(&format!(
                "fix(parser): keep final footer\n\n{trailer}\nMore context"
            ))
            .contains(&CommitMessageViolationCode::TrailerPlacement)
        );
    }
    assert!(
        error_codes("fix(parser): keep footer contiguous\n\nRefs: #42\n\nCloses: #7")
            .contains(&CommitMessageViolationCode::TrailerPlacement)
    );
}

#[test]
fn breaking_change_marker_requires_exactly_one_trailer() {
    assert!(
        error_codes("feat(api)!: remove legacy parser")
            .contains(&CommitMessageViolationCode::BreakingChangeMismatch)
    );
    assert!(
        error_codes("feat(api): remove legacy parser\n\nBREAKING-CHANGE: migrate callers")
            .contains(&CommitMessageViolationCode::BreakingChangeMismatch)
    );
    let duplicate = error_codes(
        "feat(api)!: remove legacy parser\n\nBREAKING-CHANGE: migrate callers\nBREAKING-CHANGE: remove fallback",
    );
    assert!(duplicate.contains(&CommitMessageViolationCode::DuplicateTrailer));
    assert!(duplicate.contains(&CommitMessageViolationCode::BreakingChangeMismatch));
}

#[test]
fn revert_requires_body_and_one_full_hexadecimal_object_id() {
    for object_id in [
        "a".repeat(40),
        "b".repeat(64),
        "A".repeat(40),
        "B".repeat(64),
        "aB09".repeat(10),
    ] {
        let result = validate_commit_message(&format!(
            "revert(parser): restore previous parser\n\nThe replacement regressed selectors.\n\nReverts: {object_id}"
        ));
        assert!(result.is_valid(), "{:?}", result.errors());
    }
    let incomplete = error_codes("revert(parser): restore previous parser");
    assert!(incomplete.contains(&CommitMessageViolationCode::RevertBodyMissing));
    assert!(incomplete.contains(&CommitMessageViolationCode::RevertsMissing));
    let empty_body = error_codes(&format!(
        "revert(parser): restore previous parser\n\n \t\n\nReverts: {}",
        "a".repeat(40)
    ));
    assert!(empty_body.contains(&CommitMessageViolationCode::RevertBodyMissing));
    for object_id in [
        "a".repeat(39),
        "a".repeat(41),
        "a".repeat(63),
        "a".repeat(65),
        "z".repeat(40),
        format!(" {}", "a".repeat(40)),
        format!("{} ", "a".repeat(40)),
        "abc123".to_owned(),
    ] {
        assert!(error_codes(&format!("revert(parser): restore previous parser\n\nThe replacement regressed selectors.\n\nReverts: {object_id}")).contains(&CommitMessageViolationCode::RevertsInvalidObjectId));
    }
    let forbidden = error_codes(&format!(
        "fix(parser): restore previous parser\n\nReverts: {}",
        "a".repeat(40)
    ));
    assert!(forbidden.contains(&CommitMessageViolationCode::RevertsForbidden));
    let duplicate = error_codes(&format!(
        "revert(parser): restore previous parser\n\nThe replacement regressed selectors.\n\nReverts: {}\nReverts: {}",
        "a".repeat(40),
        "b".repeat(40)
    ));
    assert!(duplicate.contains(&CommitMessageViolationCode::DuplicateTrailer));
}

#[test]
fn crlf_is_rejected_with_authored_subject_and_line_provenance() {
    let result = validate_commit_message("fix(parser): preserve source\r\n");
    assert_eq!(result.subject(), "fix(parser): preserve source\r");
    assert_eq!(
        result.errors()[0].code(),
        CommitMessageViolationCode::CarriageReturn
    );
    assert_eq!(result.errors()[0].line(), Some(1));
    let body = validate_commit_message("fix(parser): preserve source\n\nbody\r\n");
    assert_eq!(body.errors()[0].line(), Some(3));
}

#[test]
fn diagnostic_limit_is_sixty_four_and_prose_does_not_echo_authored_controls() {
    let trailers = (0..200)
        .map(|index| format!("Private{index}: \u{1b}[31msecret\t\n"))
        .collect::<String>();
    let result = validate_commit_message(&format!("fix(parser): limit reports\n\n{trailers}"));
    assert_eq!(result.errors().len(), 64);
    for (index, error) in result.errors().iter().enumerate() {
        assert_eq!(error.code(), CommitMessageViolationCode::TrailerNotAllowed);
        assert_eq!(error.line(), Some(index + 3));
        assert!(!error.message().contains("Private"));
        assert!(!error.message().contains("secret"));
        assert!(
            error
                .message()
                .bytes()
                .all(|byte| (0x20..=0x7e).contains(&byte))
        );
        assert_eq!(error.code().as_str(), "trailer_not_allowed");
    }
}
