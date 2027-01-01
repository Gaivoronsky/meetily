//! Whether two tasks are the same one. A model finds the same task in other words every time.
//!
//! If two tasks are taken for one, one of them is lost, and nobody learns of it. So with another name or another number they
//! are two, whatever else is equal. What is not noticed:
//!
//! - a name that begins the text, because every first word has a capital letter, or one that has none
//! - Александр and Александра, who are called alike in some cases, and the same for other pairs
//! - long words with the same five letters at the beginning: "Переслать договор" and "Пересмотреть договор"
//!
//! And these stay two, although they are the same: a name or a number that is written in another way, such as "Jira" and
//! "Джира", or 10 000 and 10000, and a text in another language. In German every noun counts as a name.

use crate::database::repositories::person::is_person;
use crate::database::repositories::task::TaskPerson;
use std::collections::BTreeSet;

/// Of the words of the shorter text, so much has to be in the other one: "Order the chairs for the new office" is not "Order the
/// laptops for the new office"
const ENOUGH: f64 = 1.0;
/// The same, if there are at most so many lines from one to the other
const ENOUGH_NEARBY: f64 = 0.6;
const NEARBY: usize = 3;
/// The same, if both were said in one line
const ENOUGH_IN_A_LINE: f64 = 0.4;
/// Endings change, and the beginning of a word stays: "договор" and "договора", "report" and "reports"
const BEGINNING: usize = 5;
/// "Review the report" and "Send the report" are not the same because of "the".
const FILLERS: [&str; 16] = ["the", "and", "for", "with", "from", "that", "this", "для", "или", "что", "как", "это", "про", "при", "над", "под"];

/// What a name ends with in Russian: Борис and Иванов, Анна and Саша, Мария, Игорь and Андрей, Достоевский
const ENDINGS: [&[&str]; 4] = [
    &["", "а", "у", "е", "ом", "ем", "ым"],
    &["а", "ы", "и", "е", "у", "ой", "ей"],
    &["ь", "й", "я", "ю", "е", "и", "ем", "ей", "ью"],
    &["ий", "ый", "ой", "ого", "его", "ому", "ему", "им", "ым", "ом", "ем", "ая", "яя", "ую", "юю", "ей", "ое", "ее", "ые", "ие", "ых", "их"],
];
/// From one to ten
const NUMBERS: [&[&str]; 10] = [
    &["one", "first", "один", "одной", "первый"],
    &["two", "second", "два", "двух", "двум", "второй"],
    &["three", "third", "три", "трех", "трем", "третий", "третьей"],
    &["four", "fourth", "четыре", "четырех", "четвертый"],
    &["five", "fifth", "пять", "пятый"],
    &["six", "sixth", "шесть", "шестой"],
    &["seven", "seventh", "семь", "седьмой"],
    &["eight", "eighth", "восемь", "восьмой"],
    &["nine", "ninth", "девять", "девятый"],
    &["ten", "tenth", "десять", "десятый"],
];
/// The report for January is not that for February. In English these have a capital letter, and count as names.
const DAYS_AND_MONTHS: [&str; 19] = [
    "понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье",
    "январь", "февраль", "март", "апрель", "май", "июнь", "июль", "август", "сентябрь", "октябрь", "ноябрь", "декабрь",
];

/// What tells one task from another
#[derive(Clone, Copy)]
pub struct Compared<'a> {
    pub text: &'a str,
    pub owner: Option<&'a TaskPerson>,
    /// The number of the line in which it was said
    pub line: Option<usize>,
}

/// How much two tasks that are the same one are alike. The greater one is the better match.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Likeness {
    /// Comes first: "Send the report" can be said to two people in one line.
    owners: Owners,
    /// The part of the words, from 0 to 1
    words: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
enum Owners {
    TwoPeople,
    /// "Speaker 2" can be anybody, and "Anna" can be Anna Petrova.
    Unclear,
    Same,
}

/// Nothing if these are two tasks
pub fn likeness(one: Compared, other: Compared) -> Option<Likeness> {
    if differ(&names(one.text), &names(other.text), has_more_names) || differ(&numbers(one.text), &numbers(other.text), has_more_numbers) {
        return None;
    }
    let away = one.line.zip(other.line).map(|(one, other)| one.abs_diff(other));
    let words = words_in_both(one, other, away == Some(0));
    let owners = owners(one.owner, other.owner);
    let enough = match away {
        Some(0) => ENOUGH_IN_A_LINE,
        Some(1..=NEARBY) => ENOUGH_NEARBY,
        _ => ENOUGH,
    };
    let is_same = words >= enough && (owners != Owners::TwoPeople || away == Some(0));
    is_same.then_some(Likeness { owners, words })
}

fn small(text: &str) -> String {
    text.trim().to_lowercase().replace('ё', "е")
}

fn parts(text: &str) -> impl Iterator<Item = &str> {
    text.split(|letter: char| !letter.is_alphanumeric()).filter(|part| !part.is_empty())
}

fn has_digit(word: &str) -> bool {
    word.contains(|letter: char| letter.is_ascii_digit())
}

/// Without short ones, but with "Q1" and numbers
fn words(text: &str) -> BTreeSet<String> {
    let has_meaning = |word: &String| (word.chars().count() >= 3 || has_digit(word)) && !FILLERS.contains(&word.as_str());
    parts(text).map(|part| number(part).unwrap_or_else(|| small(part))).filter(has_meaning).collect()
}

/// The part of the words of the shorter text
fn words_in_both(one: Compared, other: Compared, are_in_one_line: bool) -> f64 {
    let (first, second) = (words(one.text), words(other.text));
    let count = |words: &BTreeSet<String>, others: &BTreeSet<String>| words.iter().filter(|word| others.iter().any(|other| begin_alike(word, other, are_in_one_line))).count();
    match first.len().min(second.len()) {
        0 => f64::from(small(one.text) == small(other.text)),
        // Two words of one text can be like the same word of the other one
        shorter => count(&first, &second).min(count(&second, &first)) as f64 / shorter as f64,
    }
}

/// In one line less is enough, for the endings of short words: "Олегу" and "Олегом", "счет" and "счета". Elsewhere "план" and
/// "плату" would be the same.
fn begin_alike(one: &str, other: &str, are_in_one_line: bool) -> bool {
    let shorter = one.chars().count().min(other.chars().count());
    let common = common(one, other);
    one == other || common >= BEGINNING || are_in_one_line && common >= 3.max(shorter - 1)
}

/// So many letters at the beginning are the same
fn common(one: &str, other: &str) -> usize {
    one.chars().zip(other.chars()).take_while(|(one, other)| one == other).count()
}

/// Whether each has something that the other one does not have. If only one has more, it is the one with more details.
fn differ(one: &[String], other: &[String], has_more: fn(&[String], &[String]) -> bool) -> bool {
    has_more(one, other) && has_more(other, one)
}

fn has_more_names(one: &[String], other: &[String]) -> bool {
    one.iter().any(|name| !other.iter().any(|known| is_same_name(name, known)))
}

/// How often matters: 2.1 and 2.2, 10:00 and 10:10
fn has_more_numbers(one: &[String], other: &[String]) -> bool {
    let count = |numbers: &[String], number: &String| numbers.iter().filter(|known| *known == number).count();
    one.iter().any(|number| count(one, number) > count(other, number))
}

/// Every word with a capital letter after the first one. Not "Speaker 2", who can be Anna by now.
fn names(text: &str) -> Vec<String> {
    let names = parts(text).skip(1).filter(|part| part.starts_with(char::is_uppercase) && !has_digit(part)).map(small);
    // These lose a letter: Павлу, Льву
    let stem = |name: String| match name.as_str() {
        "павел" => "павл".to_string(),
        "лев" => "льв".to_string(),
        _ => name,
    };
    names.filter(|name| name != "speaker").map(stem).collect()
}

/// Also days and months, by their names
fn numbers(text: &str) -> Vec<String> {
    parts(text).filter_map(number).collect()
}

/// "2" for "2", "Q2", "second" and "второго"
fn number(word: &str) -> Option<String> {
    if has_digit(word) {
        return Some(word.chars().filter(char::is_ascii_digit).collect());
    }
    let word = small(word);
    let is_word = |known: &&str| is_same_name(&word, known);
    let number = NUMBERS.iter().position(|words| words.iter().any(|known| is_word(known))).map(|index| (index + 1).to_string());
    number.or_else(|| DAYS_AND_MONTHS.into_iter().find(is_word).map(str::to_string))
}

/// In any case of Russian: "Анна" and "Анне", "второй" and "второго"
fn is_same_name(one: &str, other: &str) -> bool {
    let fits = |begin: usize| {
        let [one, other] = [one, other].map(|word| word.char_indices().nth(begin).map_or("", |(at, _)| &word[at..]));
        ENDINGS.iter().any(|endings| endings.contains(&one) && endings.contains(&other))
    };
    one == other || (2..=common(one, other)).any(fits)
}

fn owners(one: Option<&TaskPerson>, other: Option<&TaskPerson>) -> Owners {
    if one == other {
        return Owners::Same;
    }
    let is_somebody = |person: &&TaskPerson| person.is_user || is_person(&person.name);
    let (Some(one), Some(other)) = (one.filter(is_somebody), other.filter(is_somebody)) else { return Owners::Unclear };
    let of_name = |person: &TaskPerson| parts(&person.name).map(small).collect::<BTreeSet<_>>();
    let are_two = match (&one.person_id, &other.person_id) {
        _ if one.is_user || other.is_user => one.is_user != other.is_user,
        (Some(one), Some(other)) => one != other,
        _ => of_name(one).is_disjoint(&of_name(other)),
    };
    if are_two { Owners::TwoPeople } else { Owners::Unclear }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many lines there can be from one task to the other. Without a number one of them has no line.
    const AWAY: [Option<usize>; 5] = [Some(0), Some(1), Some(NEARBY), Some(NEARBY + 1), None];

    fn somebody(name: &str) -> TaskPerson {
        TaskPerson { name: name.into(), is_user: name == "You", person_id: None }
    }

    /// At which of these distances they are the same
    fn same_at(one: &str, other: &str) -> Vec<Option<usize>> {
        let of = |text, line| Compared { text, owner: None, line };
        let is_same = |away: &Option<usize>| {
            let (one, other) = (of(one, Some(9)), of(other, away.map(|away| 9 + away)));
            let (result, back) = (likeness(one, other), likeness(other, one));
            assert_eq!(result, back);
            result.is_some()
        };
        AWAY.into_iter().filter(is_same).collect()
    }

    #[test]
    fn a_task_in_other_words_is_the_same() {
        for (one, other) in [
            ("Send the draft of the contract to Boris", "Send Boris the contract draft."),
            ("Prepare 3 slides about the budget", "prepare slides: budget"),
            ("Отправить Борису черновик договора", "Отправить черновик договора Борису до пятницы"),
            ("Подготовить отчёт о продажах", "подготовь отчет по продажам"),
            ("Call Anna", "Call Anna about the new office"),
            ("Передать Павлу ключи от офиса", "Передать ключи от офиса Павлу Кузнецову"),
            ("Дописать тексты для сайта и прислать Тимуру", "Дописать тексты сайта, прислать их Тимуру к пятнице"),
            ("Подготовить отчёт за первый квартал", "Подготовить отчёт за 1 квартал"),
            ("Prepare the numbers for Q2", "Prepare numbers for the second quarter"),
            // Without a word that is long enough
            ("QA", "qa "),
        ] {
            assert_eq!(same_at(one, other), AWAY, "{one} / {other}");
        }
    }

    #[test]
    fn the_nearer_they_are_the_less_is_enough() {
        for (one, other) in [
            ("Прислать тексты Тимуру", "Отправить тексты Тимуру"),
            ("Отправить договор клиенту", "Подписать договор с клиентом"),
            ("Выставить счёт Ивану на оплату", "Отправить Ивану счёт на оплату"),
            ("Забронировать переговорку на среду", "Найти переговорку на среду"),
            ("Book the big room for the demo", "Reserve the room for the demo"),
            // She has got a name meanwhile
            ("Send the draft to Speaker 2", "Send the draft to Anna"),
        ] {
            assert_eq!(same_at(one, other), AWAY[..3], "{one} / {other}");
        }
        for (one, other) in [
            ("Позвонить Олегу", "Созвониться с Олегом"),
            ("Написать Вере про бюджет", "Уточнить у Веры бюджет"),
            ("Выставить счёт Ивану", "Отправить Ивану счета"),
            ("Обновить сайт", "Внести правки на сайте"),
            ("Скинуть Паше ссылку на макеты", "Отправить макеты Паше в чат"),
            ("Ping Sergey about the invoice", "Remind Sergey to pay the invoice"),
            ("Ask Boris about the prices of hosting", "Look for hosting for Boris until summer"),
        ] {
            assert_eq!(same_at(one, other), AWAY[..1], "{one} / {other}");
        }
    }

    #[test]
    fn two_tasks_with_some_words_in_common_stay_two() {
        // In one line, what is done with the same thing is one task
        for (one, other) in [
            ("Send the report", "Review the report"),
            ("Call the client", "Write to the client"),
            ("Отправить договор", "Проверить договор"),
            // The endings of short words count only in one line
            ("Уточнить план", "Уточнить плату"),
            ("Check the mail", "Check the main page"),
        ] {
            assert_eq!(same_at(one, other), AWAY[..1], "{one} / {other}");
        }
        // Long ones, in different parts of a meeting
        for (one, other) in [
            ("Подготовить макеты для страницы оплаты сайта", "Подготовить тексты для страницы оплаты сайта"),
            ("Отправить клиенту договор на поставку серверов", "Отправить клиенту счёт на поставку серверов"),
            ("Order the laptops for the new sales team", "Order the chairs for the new sales team"),
        ] {
            assert_eq!(same_at(one, other), AWAY[..3], "{one} / {other}");
        }
        for (one, other) in [
            ("Подготовить слайды для встречи", "Найти комнату для встречи"), ("Ask Boris about prices", "Book a room for Monday"), ("QA", "PR"), ("QA", "Call Anna"),
        ] {
            assert!(same_at(one, other).is_empty(), "{one} / {other}");
        }
    }

    #[test]
    fn another_name_or_number_makes_two_tasks() {
        for (one, other) in [
            ("Send the invoice to Anna", "Send the invoice to Boris"),
            ("Позвонить клиенту из Казани", "Позвонить клиенту из Москвы"),
            ("Подготовить отчёт за 1 квартал", "Подготовить отчёт за 2 квартал"),
            ("Prepare the report for Q1", "Prepare the report for Q2"),
            ("Fix bug 12", "Fix bug 34"),
            ("Написать Вере про отпуск", "Написать Веронике про отпуск"),
            ("Напомнить Пете про отпуск", "Напомнить Петру про отпуск"),
            // "I will call Anna and Boris"
            ("Call Anna", "Call Boris"),
            ("Позвонить Анне", "Позвонить Борису"),
            // As people speak
            ("Созвониться с Юлей насчёт макетов", "Созвониться с Юрием насчёт макетов"),
            ("Забрать ключи у Ольги", "Забрать ключи у Олега"),
            ("Написать Ивану про договор", "Написать Иванову про договор"),
            ("Отправить счёт Анне и Вере", "Отправить счёт Анне и Павлу"),
            ("Сверстать первый экран", "Сверстать второй экран"),
            ("Перевести подрядчику 1500 рублей", "Перевести подрядчику 2500 рублей"),
            ("Сдать отчёт за январь", "Сдать отчёт за февраль"),
            ("Send the deck to Kate by noon", "Send the deck to Mike by noon"),
            ("Book a table for two at the Italian place", "Book a table for six at the Italian place"),
            ("Remind Speaker 2 about the survey", "Remind Speaker 3 about the survey"),
            ("Get the numbers for June from finance", "Get the numbers for July from finance"),
            ("Выпустить версию 2.1", "Выпустить версию 2.2"),
            ("Перенести созвон на 10:00", "Перенести созвон на 10:10"),
        ] {
            assert!(same_at(one, other).is_empty(), "{one} / {other}");
        }
    }

    /// See the beginning of this file
    #[test]
    fn what_is_not_noticed() {
        for (one, other) in [("Переслать договор", "Пересмотреть договор"), ("Отправить счёт Александру", "Отправить счёт Александре")] {
            assert_eq!(same_at(one, other), AWAY, "{one} / {other}");
        }
        assert_eq!(same_at("Анне отправить договор", "Борису отправить договор"), AWAY[..3]);
        for (one, other) in [("Send the contract to Boris", "Отправить договор Борису"), ("Настроить Jira", "Настроить Джиру"), ("Перевести 10 000", "Перевести 10000")] {
            assert!(same_at(one, other).is_empty(), "{one} / {other}");
        }
    }

    #[test]
    fn a_name_is_the_same_in_every_case() {
        for names in [
            "Анна Анны Анне Анну Анной", "Саша Саши Саше Сашу Сашей", "Мария Марии Марию Марией", "Оля Оли Оле Олю Олей", "Борис Бориса Борису Борисом Борисе",
            "Игорь Игоря Игорю Игорем Игоре", "Андрей Андрея Андрею Андреем Андрее", "Пётр Петра Петру Петром Петре", "Павел Павла Павлу Павлом Павле",
            "Артём Артёма Артёму Артёмом", "Максим Максима Максиму Максимом", "Иванов Иванова Иванову Ивановым", "Толстой Толстого Толстому Толстым Толстом",
            "Достоевский Достоевского Достоевскому Достоевским", "Каменская Каменской Каменскую", "Казань Казани Казанью", "Anna Anna",
        ] {
            let names: Vec<_> = names.split(' ').map(|name| super::names(&format!("Call {name}"))).collect();
            for (one, other) in names.iter().flat_map(|one| names.iter().map(move |other| (one, other))) {
                assert!(!differ(one, other, has_more_names), "{one:?} / {other:?}");
            }
        }
        for pair in ["Вера Вероника", "Анна Антон", "Аня Анна", "Марина Мария", "Ольга Олег", "Юля Юрий", "Иван Иванов", "Лена Лёня", "Виктор Виктория", "Anna Anne", "Jon Jones"] {
            let (one, other) = pair.split_once(' ').unwrap();
            assert!(!is_same_name(&small(one), &small(other)), "{pair}");
        }
    }

    #[test]
    fn a_number_is_the_same_in_words() {
        for (text, expected) in [
            ("2 Q2 2-й second два двух второй второго вторую", "2"), ("Третий третьего третьему третью третья third", "3"), ("четвёртый четвертого четыре", "4"), ("пять пяти пятого", "5"),
            ("мая май", "май"), ("вторник вторника", "вторник"), ("четверг четвергам", "четверг"), ("среду среда", "среда"),
        ] {
            let numbers: BTreeSet<_> = numbers(text).into_iter().collect();
            assert_eq!(numbers, [expected.to_string()].into(), "{text}");
        }
        for text in ["двери", "семья", "для", "трибуна", "a report", "пятно"] {
            assert!(numbers(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn the_same_words_for_two_people_are_two_tasks() {
        let are_two = |one: &str, other: &str| owners(Some(&somebody(one)), Some(&somebody(other))) == Owners::TwoPeople;
        for (one, other) in [("Anna", "Boris"), ("You", "Anna"), ("Anna", "You"), ("Анна", "Борис")] {
            assert!(are_two(one, other), "{one} / {other}");
        }
        for (one, other) in [("Anna", "anna"), ("Anna", "Anna Petrova"), ("You", "You"), ("Anna", "Speaker 2"), ("Speaker 1", "Speaker 2"), ("You", "Them")] {
            assert!(!are_two(one, other), "{one} / {other}");
        }
        assert_eq!(owners(Some(&somebody("Anna")), None), Owners::Unclear);
        // Two people can have one name, and one person can have got another name
        let known = |name: &str, id: &str| TaskPerson { person_id: Some(id.into()), ..somebody(name) };
        assert_eq!(owners(Some(&known("Anna", "a")), Some(&known("Anna", "b"))), Owners::TwoPeople);
        assert_eq!(owners(Some(&known("Anna", "a")), Some(&known("Maria", "a"))), Owners::Unclear);

        let (anna, boris) = (somebody("Anna"), somebody("Boris"));
        let of = |owner, line| Compared { text: "Send the report", owner: Some(owner), line: Some(line) };
        assert!(likeness(of(&anna, 1), of(&boris, 2)).is_none());
        // The user has given the task to another person. But whoever had it is the better match
        assert!(likeness(of(&anna, 1), of(&anna, 2)) > likeness(of(&anna, 1), of(&boris, 1)));
        assert!(likeness(of(&anna, 1), of(&boris, 1)).is_some());
    }
}
