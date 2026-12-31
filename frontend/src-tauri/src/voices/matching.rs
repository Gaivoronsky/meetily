//! Who a speaker of a meeting is, by the likeness of the voices. These are only the rules: nothing is read or written here.

use super::fingerprint::{likeness, Fingerprint};
use std::collections::BTreeSet;

// How much a voice is like the best sample of a person. Measured with fingerprints of `fingerprint::model`.

/// From here on it is this person, if it is not nearly as much like somebody else
const SURE: f32 = 0.72;
/// So much more than like the next person
const GAP: f32 = 0.05;
/// From here on it can be this person
const ASK: f32 = 0.60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guess {
    /// It is this person
    Named,
    /// Perhaps it is
    Ask,
    /// It is, but another speaker of the meeting is this person already
    Also,
}

/// The key of a speaker, a person and what to say about both. `here` are people who are in the meeting already, by a name
/// that stays. `refused` are speakers and people who they are not. Each speaker is there once at most, and each person is
/// `Named` once at most.
pub fn guesses(speakers: &[(String, Fingerprint)], known: &[(String, Vec<Fingerprint>)], here: &BTreeSet<String>, refused: &BTreeSet<(String, String)>) -> Vec<(String, String, Guess)> {
    let nearest: Vec<Nearest> = speakers.iter().filter_map(|(key, voice)| nearest(key, voice, known, refused)).collect();
    let mut found = Vec::new();
    for one in &nearest {
        let is_here = here.contains(one.person);
        let sure = nearest.iter().filter(|other| other.is_sure && other.person == one.person);
        // Of equal ones the first
        let named = sure.reduce(|best, other| if other.likeness > best.likeness { other } else { best }).filter(|_| !is_here);
        let guess = match named {
            Some(named) if named.key == one.key => Guess::Named,
            _ if one.is_sure => Guess::Also,
            None if !is_here => Guess::Ask,
            // The one who is sure is enough
            _ => continue,
        };
        found.push((one.key.to_string(), one.person.to_string(), guess));
    }
    found
}

/// The person whose voice is most like that of a speaker
struct Nearest<'a> {
    key: &'a str,
    person: &'a str,
    likeness: f32,
    is_sure: bool,
}

/// Nothing if the voice is not like anybody's
fn nearest<'a>(key: &'a str, voice: &Fingerprint, known: &'a [(String, Vec<Fingerprint>)], refused: &BTreeSet<(String, String)>) -> Option<Nearest<'a>> {
    let best_sample = |samples: &[Fingerprint]| samples.iter().map(|sample| likeness(voice, sample)).reduce(f32::max);
    let candidates = known.iter().filter(|(person, _)| !refused.contains(&(key.to_string(), person.clone())));
    let mut people: Vec<(&str, f32)> = candidates.filter_map(|(person, samples)| Some((person.as_str(), best_sample(samples)?))).collect();
    people.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (person, likeness) = *people.first()?;
    let is_far_ahead = people.get(1).is_none_or(|next| likeness - next.1 >= GAP);
    (likeness >= ASK).then_some(Nearest { key, person, likeness, is_sure: likeness >= SURE && is_far_ahead })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::voice::made_up::{like, one};
    use Guess::*;

    /// Anna, Boris and Vera have the first three voices. Whose voices the speakers a, b and c have, and what is found.
    fn found(speakers: &[&[f32]], here: &[&str], refused: &[(&str, &str)]) -> Vec<(String, String, Guess)> {
        let known = ["anna", "boris", "vera"].into_iter().enumerate().map(|(voice, person)| (person.to_string(), vec![one(voice)]));
        found_among(speakers, &known.collect::<Vec<_>>(), here, refused)
    }

    fn found_among(speakers: &[&[f32]], known: &[(String, Vec<Fingerprint>)], here: &[&str], refused: &[(&str, &str)]) -> Vec<(String, String, Guess)> {
        let speakers: Vec<_> = ["a", "b", "c"].into_iter().zip(speakers).map(|(key, likeness)| (key.to_string(), like(likeness))).collect();
        let here = here.iter().map(|person| person.to_string()).collect();
        let refused = refused.iter().map(|(key, person)| (key.to_string(), person.to_string())).collect();
        guesses(&speakers, known, &here, &refused)
    }

    fn all(guesses: &[(&str, &str, Guess)]) -> Vec<(String, String, Guess)> {
        guesses.iter().map(|(key, person, guess)| (key.to_string(), person.to_string(), *guess)).collect()
    }

    #[test]
    fn the_likeness_decides() {
        let cases: [(&[f32], Option<Guess>); 8] = [
            (&[1.0], Some(Named)),
            (&[0.72, 0.67], Some(Named)),
            (&[0.72, 0.68], Some(Ask)),
            (&[0.72, 0.1, 0.68], Some(Ask)),
            (&[0.719], Some(Ask)),
            (&[0.60, 0.59], Some(Ask)),
            (&[0.599], None),
            (&[-1.0], None),
        ];
        for (likeness, guess) in cases {
            assert_eq!(found(&[likeness], &[], &[]), all(&guess.map(|guess| ("a", "anna", guess)).into_iter().collect::<Vec<_>>()), "{likeness:?}");
        }
        assert!(found_among(&[&[1.0]], &[], &[], &[]).is_empty() && found(&[], &[], &[]).is_empty());
    }

    #[test]
    fn the_best_sample_of_a_person_counts() {
        // Anna has two that are nearly as good, and one of an old microphone
        let known = [("anna".to_string(), vec![one(5), one(0), like(&[0.99])]), ("boris".to_string(), vec![one(1)])];
        assert_eq!(found_among(&[&[0.75, 0.6]], &known, &[], &[]), all(&[("a", "anna", Named)]));
    }

    #[test]
    fn who_was_refused_does_not_count() {
        assert_eq!(found(&[&[0.9, 0.3]], &[], &[("a", "anna")]), []);
        assert_eq!(found(&[&[0.7, 0.6]], &[], &[("a", "anna")]), all(&[("a", "boris", Ask)]));
        // Not for the gap either
        assert_eq!(found(&[&[0.70, 0.71]], &[], &[("a", "anna")]), all(&[("a", "boris", Ask)]));
        assert_eq!(found(&[&[0.68, 0.72]], &[], &[("a", "anna")]), all(&[("a", "boris", Named)]));
        // Another speaker can still be Anna
        assert_eq!(found(&[&[0.9], &[0.8]], &[], &[("a", "anna")]), all(&[("b", "anna", Named)]));
    }

    #[test]
    fn a_person_gets_one_speaker() {
        assert_eq!(found(&[&[0.8], &[0.9], &[0.0, 0.9]], &[], &[]), all(&[("a", "anna", Also), ("b", "anna", Named), ("c", "boris", Named)]));
        // Equally much alike: whoever speaks first
        assert_eq!(found(&[&[0.8], &[0.8]], &[], &[]), all(&[("a", "anna", Named), ("b", "anna", Also)]));
        // Next to a sure one nobody asks about another who is only a little like her
        assert_eq!(found(&[&[0.7], &[0.9], &[0.8]], &[], &[]), all(&[("b", "anna", Named), ("c", "anna", Also)]));
    }

    #[test]
    fn whoever_is_there_already_is_only_asked_about_if_it_is_sure() {
        assert_eq!(found(&[&[0.9], &[0.7], &[0.0, 0.7]], &["anna"], &[]), all(&[("a", "anna", Also), ("c", "boris", Ask)]));
        assert_eq!(found(&[&[0.8], &[0.9]], &["anna"], &[]), all(&[("a", "anna", Also), ("b", "anna", Also)]));
    }

    #[test]
    fn several_who_can_be_one_person_are_all_asked_about() {
        assert_eq!(found(&[&[0.6], &[0.71], &[0.72, 0.68]], &[], &[]), all(&[("a", "anna", Ask), ("b", "anna", Ask), ("c", "anna", Ask)]));
    }
}
