// Which words exist, as the spelling check of macOS knows them.
import AppKit
import NaturalLanguage

private enum Spelling {
  /// Languages without a dictionary call every word right, and a dictionary every word of another alphabet. So one
  /// counts only if it knows that this is no word.
  private static func languages(knowing nonsense: String) -> [String] {
    let languages = NSSpellChecker.shared.availableLanguages
    // "en_AU" and the like would ask the same again
    let main = languages.filter { !$0.contains("_") || !languages.contains(String($0.prefix { $0 != "_" })) }
    return main.filter { !has(nonsense, in: $0) }
  }
  private static let latin = languages(knowing: "xqzvkw")
  private static let cyrillic = languages(knowing: "щъжфыц")

  private static func has(_ word: String, in language: String) -> Bool {
    NSSpellChecker.shared.checkSpelling(of: word, startingAt: 0, language: language, wrap: false, inSpellDocumentWithTag: 0, wordCount: nil).length == 0
  }

  /// Those that no dictionary has. `language` is the one of the text around them. If it has no dictionary, all its words
  /// would seem to be wrong. Then only those of another alphabet count, such as an English name in a Chinese text.
  static func unknown(_ words: [String], language: String) -> [String] {
    let alphabet = Locale.Language(identifier: language).maximalIdentifier
    return words.filter { word in
      let isCyrillic = word.unicodeScalars.allSatisfy { (0x400...0x52F).contains($0.value) }
      let languages = isCyrillic ? cyrillic : latin
      let hasDictionary = languages.contains { $0 == language || $0.hasPrefix("\(language)_") }
      if !hasDictionary && alphabet.contains(isCyrillic ? "Cyrl" : "Latn") { return false }
      return !languages.isEmpty && !languages.contains { has(word, in: $0) }
    }
  }
}

/// A JSON list of words from `text`. Returns those that are surely no words. Not on the main thread.
@_cdecl("dictation_unknown_words")
public func dictationUnknownWords(_ json: UnsafePointer<CChar>, _ text: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>? {
  guard let words = try? JSONDecoder().decode([String].self, from: Data(String(cString: json).utf8)),
        let language = NLLanguageRecognizer.dominantLanguage(for: String(cString: text))?.rawValue else { return nil }
  let unknown = DispatchQueue.main.sync { Spelling.unknown(words, language: language) }
  return (try? JSONEncoder().encode(unknown)).flatMap { strdup(String(decoding: $0, as: UTF8.self)) }
}
