use talkloft_config::{Dictionary, Replacement};

use super::*;

fn rule(pattern: &str, to: &str) -> Replacement {
    Replacement {
        pattern: pattern.to_owned(),
        to: to.to_owned(),
        regex: false,
        particles: true,
    }
}

fn dict(rules: Vec<Replacement>) -> Dictionary {
    Dictionary {
        replacements: rules,
        ..Dictionary::default()
    }
}

fn apply(rules: Vec<Replacement>, text: &str) -> String {
    Replacer::new(&dict(rules))
        .apply(&Sensitive::from(text))
        .text
        .expose()
        .clone()
}

/// config.md 「dictionary.yaml」 의 예시 규칙.
fn design_rules() -> Vec<Replacement> {
    vec![
        rule("리액트", "React"),
        rule("유즈 이펙트", "useEffect"),
        Replacement {
            regex: true,
            ..rule("쿠버(네티스|네티즈)", "Kubernetes")
        },
        Replacement {
            particles: false,
            ..rule("톡 로프트", "talkloft")
        },
    ]
}

#[test]
fn keeps_trailing_particle() {
    assert_eq!(apply(design_rules(), "리액트를 썼다"), "React를 썼다");
    assert_eq!(
        apply(design_rules(), "리액트에서는 안 돼"),
        "React에서는 안 돼"
    );
    assert_eq!(
        apply(design_rules(), "유즈 이펙트가 두 번 돈다"),
        "useEffect가 두 번 돈다"
    );
}

#[test]
fn plain_word_boundaries() {
    assert_eq!(apply(design_rules(), "리액트"), "React");
    assert_eq!(apply(design_rules(), "리액트, 뷰"), "React, 뷰");
    assert_eq!(apply(design_rules(), "(리액트)"), "(React)");
    // 앞이 같은 단어의 일부면 치환하지 않는다.
    assert_eq!(apply(design_rules(), "프리액트"), "프리액트");
    // 뒤가 조사가 아닌 글자로 이어지면 다른 단어다.
    assert_eq!(apply(design_rules(), "리액트네이티브"), "리액트네이티브");
}

#[test]
fn particles_false_requires_word_boundary() {
    assert_eq!(apply(design_rules(), "톡 로프트 좋아"), "talkloft 좋아");
    assert_eq!(apply(design_rules(), "톡 로프트를 켜"), "톡 로프트를 켜");
}

#[test]
fn longer_match_wins_regardless_of_file_order() {
    let rules = vec![
        rule("리액트", "React"),
        rule("리액트 네이티브", "React Native"),
    ];
    assert_eq!(
        apply(rules, "리액트 네이티브로 만들고 리액트도 써"),
        "React Native로 만들고 React도 써"
    );
}

#[test]
fn replaced_text_is_not_replaced_again() {
    // 짧은 규칙이 긴 규칙의 결과나 그 안쪽을 다시 바꾸지 않는다.
    let rules = vec![
        rule("유즈 이펙트", "useEffect"),
        rule("이펙트", "effect"),
        rule("useEffect", "WRONG"),
    ];
    assert_eq!(
        apply(rules, "유즈 이펙트를 쓰고 이펙트도"),
        "useEffect를 쓰고 effect도"
    );
}

#[test]
fn regex_rule() {
    assert_eq!(
        apply(design_rules(), "쿠버네티즈에 올렸다"),
        "Kubernetes에 올렸다"
    );
    assert_eq!(apply(design_rules(), "쿠버네티스"), "Kubernetes");
    assert_eq!(apply(design_rules(), "쿠버네틱"), "쿠버네틱");
}

#[test]
fn regex_replacement_is_literal() {
    let rules = vec![Replacement {
        regex: true,
        ..rule("깃(헙|허브)", "Git$1Hub")
    }];
    assert_eq!(apply(rules, "깃헙에"), "Git$1Hub에");
}

#[test]
fn broken_regex_rule_is_skipped_others_apply() {
    let rules = vec![
        Replacement {
            regex: true,
            ..rule("쿠버(", "Kubernetes")
        },
        rule("리액트", "React"),
    ];
    let replacer = Replacer::new(&dict(rules));
    assert_eq!(replacer.skipped(), &[0]);
    let out = replacer.apply(&Sensitive::from("쿠버( 리액트를"));
    assert_eq!(out.text.expose(), "쿠버( React를");
}

#[test]
fn empty_matches_are_ignored() {
    let rules = vec![Replacement {
        regex: true,
        ..rule("x*", "Y")
    }];
    assert_eq!(apply(rules, "가나 다"), "가나 다");
}

#[test]
fn case_sensitive_literal() {
    let rules = vec![rule("react", "React")];
    assert_eq!(apply(rules, "React react"), "React React");
}

#[test]
fn hits_record_rule_and_char_positions() {
    let out =
        Replacer::new(&dict(design_rules())).apply(&Sensitive::from("음 리액트를 쿠버네티즈에"));
    let hits: Vec<_> = out
        .hits
        .iter()
        .map(|h| {
            (
                h.rule.as_str(),
                h.to.as_str(),
                h.start,
                h.end,
                h.matched.expose().as_str(),
            )
        })
        .collect();
    assert_eq!(
        hits,
        vec![
            ("리액트", "React", 2, 5, "리액트"),
            ("쿠버(네티스|네티즈)", "Kubernetes", 7, 12, "쿠버네티즈"),
        ]
    );
    assert_eq!(out.text.expose(), "음 React를 Kubernetes에");
}

#[test]
fn no_rules_returns_input() {
    let out = Replacer::default().apply(&Sensitive::from("그대로"));
    assert_eq!(out.text.expose(), "그대로");
    assert!(out.hits.is_empty());
}

#[test]
fn particle_list_examples() {
    for (input, expected) in [
        ("리액트가", "React가"),
        ("리액트는", "React는"),
        ("리액트의", "React의"),
        ("리액트로", "React로"),
        ("리액트랑", "React랑"),
        ("리액트까지도", "React까지도"),
        ("리액트예요", "React예요"),
        ("리액트입니다", "React입니다"),
        ("리액트인데", "React인데"),
    ] {
        assert_eq!(apply(design_rules(), input), expected, "{input}");
    }
}

/// 리뷰에서 빠졌다고 짚은 조사·서술격 조사 활용형.
#[test]
fn more_particles_from_review() {
    let rules = vec![
        rule("리액트", "React"),
        rule("커밋", "commit"),
        rule("노드", "Node"),
    ];
    for (input, expected) in [
        ("커밋마다", "commit마다"),
        ("노드한테서", "Node한테서"),
        ("노드에게서", "Node에게서"),
        ("리액트밖에", "React밖에"),
        ("리액트뿐이야", "React뿐이야"),
        ("리액트대로", "React대로"),
        ("커밋씩", "commit씩"),
        ("리액트쯤", "React쯤"),
        ("리액트같이", "React같이"),
        ("리액트죠", "React죠"),
        ("리액트지", "React지"),
        ("리액트잖아", "React잖아"),
        ("리액트였어", "React였어"),
        ("리액트였는데요", "React였는데요"),
        ("리액트였다", "React였다"),
        ("커밋이었고", "commit이었고"),
        ("노드였습니다", "Node였습니다"),
    ] {
        assert_eq!(apply(rules.clone(), input), expected, "{input}");
    }
    // 목록에 없는 글자가 붙으면 여전히 다른 단어다.
    assert_eq!(apply(rules, "노드제이에스"), "노드제이에스");
}

/// 결정 11: 복수 접미사 `들`과 `하다` 활용형도 조사처럼 붙으면 치환한다.
#[test]
fn plural_suffix_keeps_trailing_particle() {
    let rules = vec![rule("컴포넌트", "component")];
    for (input, expected) in [
        ("컴포넌트들", "component들"),
        ("컴포넌트들을", "component들을"),
        ("컴포넌트들이", "component들이"),
        ("컴포넌트들로", "component들로"),
    ] {
        assert_eq!(apply(rules.clone(), input), expected, "{input}");
    }
}

#[test]
fn verb_forms_are_replaced() {
    let rules = vec![rule("커밋", "commit")];
    for (input, expected) in [
        ("커밋해", "commit해"),
        ("커밋해요", "commit해요"),
        ("커밋해서", "commit해서"),
        ("커밋해서는", "commit해서는"),
        ("커밋했어", "commit했어"),
        ("커밋했습니다", "commit했습니다"),
        ("커밋하는", "commit하는"),
        ("커밋할", "commit할"),
        ("커밋할 때", "commit할 때"),
        ("커밋한", "commit한"),
        ("커밋합니다", "commit합니다"),
        ("커밋하다", "commit하다"),
        ("커밋하다가", "commit하다가"),
        ("커밋하고", "commit하고"),
        ("커밋하지만", "commit하지만"),
    ] {
        assert_eq!(apply(rules.clone(), input), expected, "{input}");
    }
}

/// 자주 쓰는 한 토막 꼴. 어간·어미 목록을 고칠 때 이 꼴이 모두 계속 바뀌는지가 회귀 기준선이다.
#[test]
fn common_verb_forms_are_replaced() {
    let rules = vec![rule("커밋", "commit")];
    for (input, expected) in [
        ("커밋들", "commit들"),
        ("커밋하다", "commit하다"),
        ("커밋해", "commit해"),
        ("커밋해요", "commit해요"),
        ("커밋해서", "commit해서"),
        ("커밋해도", "commit해도"),
        ("커밋해야", "commit해야"),
        ("커밋했", "commit했"),
        ("커밋했어", "commit했어"),
        ("커밋했어요", "commit했어요"),
        ("커밋했다", "commit했다"),
        ("커밋했고", "commit했고"),
        ("커밋했지", "commit했지"),
        ("커밋했던", "commit했던"),
        ("커밋했습니다", "commit했습니다"),
        ("커밋하는", "commit하는"),
        ("커밋하는데", "commit하는데"),
        ("커밋하면", "commit하면"),
        ("커밋하니", "commit하니"),
        ("커밋하지", "commit하지"),
        ("커밋하며", "commit하며"),
        ("커밋하자", "commit하자"),
        ("커밋할", "commit할"),
        ("커밋할게", "commit할게"),
        ("커밋한", "commit한"),
        ("커밋한다", "commit한다"),
        ("커밋합니다", "commit합니다"),
        ("커밋하세요", "commit하세요"),
    ] {
        assert_eq!(apply(rules.clone(), input), expected, "{input}");
    }
}

/// 어간 뒤에 어미를 이어 붙인 꼴.
#[test]
fn stem_and_ending_combinations_are_replaced() {
    let rules = vec![rule("커밋", "commit")];
    for (input, expected) in [
        ("커밋했는데", "commit했는데"),
        ("커밋했으면", "commit했으면"),
        ("커밋했으니", "commit했으니"),
        ("커밋했었어", "commit했었어"),
        ("커밋했을", "commit했을"),
        ("커밋했지만", "commit했지만"),
        ("커밋했죠", "commit했죠"),
        ("커밋했다가", "commit했다가"),
        ("커밋했나", "commit했나"),
        ("커밋하기 전에", "commit하기 전에"),
        ("커밋하게", "commit하게"),
        ("커밋하려고", "commit하려고"),
        ("커밋하려면", "commit하려면"),
        ("커밋하던", "commit하던"),
        ("커밋하자마자", "commit하자마자"),
        ("커밋할까", "commit할까"),
        ("커밋할래", "commit할래"),
        ("커밋할게요", "commit할게요"),
        ("커밋한데", "commit한데"),
        ("커밋한다고", "commit한다고"),
        ("커밋합시다", "commit합시다"),
        ("커밋하셨어요", "commit하셨어요"),
        ("커밋하시고", "commit하시고"),
        ("커밋해야지", "commit해야지"),
        ("커밋해야겠다", "commit해야겠다"),
        ("커밋해야 돼", "commit해야 돼"),
        ("커밋해야죠", "commit해야죠"),
        ("커밋하겠습니다", "commit하겠습니다"),
        ("커밋하겠다", "commit하겠다"),
        ("커밋하겠어요", "commit하겠어요"),
        ("커밋했네", "commit했네"),
        ("커밋하냐", "commit하냐"),
        ("커밋했냐", "commit했냐"),
        ("커밋했대", "commit했대"),
        ("커밋할거야", "commit할거야"),
        ("커밋할거예요", "commit할거예요"),
        ("커밋한거", "commit한거"),
        ("커밋했습니까", "commit했습니까"),
        ("커밋하기를", "commit하기를"),
        ("커밋하기로", "commit하기로"),
        ("커밋하기가", "commit하기가"),
        ("커밋하기에", "commit하기에"),
    ] {
        assert_eq!(apply(rules.clone(), input), expected, "{input}");
    }
}

/// 어간 뒤에는 조사 목록이 오지 않는다(「할인」을 막는다). 그 대가로 「활용형 + 조사」는 따로 받지 않으므로,
/// 활용형 뒤에 흔히 오는 「라」「잖아」「대로」는 어미 목록에 둔다.
#[test]
fn particle_like_endings_are_replaced() {
    let rules = vec![rule("커밋", "commit")];
    for (input, expected) in [
        ("커밋해라", "commit해라"),
        ("커밋하라고", "commit하라고"),
        ("커밋했잖아", "commit했잖아"),
        ("커밋하잖아", "commit하잖아"),
        ("커밋하는대로", "commit하는대로"),
        ("커밋했던대로", "commit했던대로"),
        ("커밋한대로", "commit한대로"),
    ] {
        assert_eq!(apply(rules.clone(), input), expected, "{input}");
    }
}

/// 「해」 뒤의 보조 용언(주다·보다·놓다·두다·버리다·드리다)과 그 어미.
#[test]
fn auxiliary_verbs_after_hae_are_replaced() {
    let rules = vec![rule("커밋", "commit")];
    for (input, expected) in [
        ("커밋해줘", "commit해줘"),
        ("커밋해주세요", "commit해주세요"),
        ("커밋해줄래", "commit해줄래"),
        ("커밋해줄게", "commit해줄게"),
        ("커밋해줬어", "commit해줬어"),
        ("커밋해주고", "commit해주고"),
        ("커밋해주면", "commit해주면"),
        ("커밋해줘야", "commit해줘야"),
        ("커밋해봐", "commit해봐"),
        ("커밋해봤어", "commit해봤어"),
        ("커밋해볼게", "commit해볼게"),
        ("커밋해보자", "commit해보자"),
        ("커밋해본", "commit해본"),
        ("커밋해놓고", "commit해놓고"),
        ("커밋해놨어", "commit해놨어"),
        ("커밋해놓은", "commit해놓은"),
        ("커밋해둘게", "commit해둘게"),
        ("커밋해버렸어", "commit해버렸어"),
        ("커밋해드릴게요", "commit해드릴게요"),
    ] {
        assert_eq!(apply(rules.clone(), input), expected, "{input}");
    }
}

#[test]
fn verb_forms_respect_particles_false() {
    let rules = vec![Replacement {
        particles: false,
        ..rule("커밋", "commit")
    }];
    assert_eq!(apply(rules.clone(), "커밋해"), "커밋해");
    assert_eq!(apply(rules, "커밋 해"), "commit 해");
}

/// 「하」로 시작하는 다른 낱말과 어미 밖의 꼴은 활용형이 아니다. 접두 일치로 잡으면 여기서 깨진다.
#[test]
fn ha_words_and_non_endings_are_not_verb_forms() {
    let rules = vec![rule("커밋", "commit")];
    for input in [
        "커밋하나",
        "커밋하나만",
        "커밋하늘",
        "커밋하루",
        "커밋하우스",
        "커밋해변",
        "커밋해시",
        "커밋할인",
        "커밋하",
        "커밋했보",
        "커밋하줘",
    ] {
        assert_eq!(apply(rules.clone(), input), input, "{input}");
    }
}

// --- 언어 팩의 붙는 꼴 방식(D-76 `text.suffixes`) ---

#[test]
fn suffix_method_none_ignores_particles_and_needs_a_word_boundary() {
    let d = dict(vec![rule("리액트", "React")]);
    let run = |method, text: &str| {
        Replacer::with_suffixes(&d, method)
            .apply(&Sensitive::from(text))
            .text
            .expose()
            .clone()
    };
    assert_eq!(
        run(SuffixMethod::KoParticles, "리액트를 쓰면"),
        "React를 쓰면"
    );
    assert_eq!(run(SuffixMethod::None, "리액트를 쓰면"), "리액트를 쓰면");
    assert_eq!(run(SuffixMethod::None, "리액트 쓰면"), "React 쓰면");
}

/// 내장 팩의 `tests.replacements` 를 core 치환기로 돌린다(LLM 없이, D-76 「기여 검증」의 치환 시험).
#[test]
fn bundled_pack_replacement_tests_pass() {
    for pack in talkloft_config::packs::bundled() {
        assert!(
            !pack.tests.replacements.is_empty(),
            "{} has no tests",
            pack.id
        );
        assert_eq!(super::run_pack_tests(pack), [], "{}", pack.id);
    }
}

/// `run_pack_tests` 는 기대와 다른 줄만 그 자리와 실제 결과로 돌려준다.
#[test]
fn pack_tests_report_the_failing_case_and_what_came_out() {
    let mut pack = talkloft_config::packs::bundled_pack("ko").unwrap().clone();
    pack.tests.replacements[0].expect = "nope".into();
    let failures = super::run_pack_tests(&pack);
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].index, 0);
    assert_ne!(failures[0].got, "nope");
}
