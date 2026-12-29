import SwiftUI

/// The last phrases, three lines, with a small wave as the cursor.
struct LiveText: View {
  let text: String
  let sound: Sound
  /// By a language model. Then there is no sound, but the cursor must show that more comes.
  var isWritten = false
  @State private var words = Words()

  var body: some View {
    let against = words.against
    LastLines(spacing: 4, lineHeight: 18, lines: 3, isRightToLeft: words.isRightToLeft) {
      ForEach(words.all) { word in
        Text(word.text).font(.system(size: 14)).foregroundStyle(.white.opacity(0.95)).transition(.blurred)
          .layoutValue(key: Glued.self, value: word.isGlued)
          .layoutValue(key: Against.self, value: against.contains(word.id))
      }
      Wave(look: WaveLook(count: 3, tallest: 10, dim: 0.9, bright: 1, isRound: true), sound: sound, mode: isWritten ? .processing : .sound).fixedSize()
        .padding(.leading, 2)
        // It jumps to the next line instead of flying through the words
        .transaction { $0.animation = nil }
    }
    .onChange(of: text, initial: true) { _, next in
      withAnimation(isMotionReduced ? nil : .easeOut(duration: 0.2)) { words.become(next) }
    }
  }
}

struct Word: Identifiable, Equatable {
  let id: Int
  let text: String
  /// Without a space before it
  let isGlued: Bool

  /// The parts of a text that stay together on a line. Chinese, Japanese or Thai have no spaces, so there
  /// every character is a part.
  static func parts(_ text: String) -> [(text: String, isGlued: Bool)] {
    text.split(separator: " ").flatMap { part -> [(String, Bool)] in
      guard part.count > 30 || part.unicodeScalars.contains(where: hasNoSpaces) else { return [(String(part), false)] }
      return part.enumerated().map { (String($1), $0 > 0) }
    }
  }

  private static func hasNoSpaces(_ scalar: Unicode.Scalar) -> Bool {
    switch scalar.value {
    case 0x0E00...0x0EFF, 0x1000...0x109F, 0x1780...0x17FF, 0x3040...0x30FF, 0x3400...0x9FFF, 0x20000...0x3FFFF: true
    default: false
    }
  }

  /// Hebrew, Arabic and their relatives. Nil without letters.
  static func isRightToLeft(_ text: String) -> Bool? {
    let letters = text.unicodeScalars.filter(\.properties.isAlphabetic)
    let fromRight = letters.filter { (0x0590...0x08FF).contains($0.value) || (0xFB1D...0xFEFC).contains($0.value) }
    return letters.isEmpty ? nil : fromRight.count * 2 > letters.count
  }
}

/// Keeps the identity of the words that are still there, so that only the new ones appear.
struct Words {
  private(set) var all: [Word] = []
  private(set) var isRightToLeft = false
  private var nextId = 0

  mutating func become(_ text: String) {
    isRightToLeft = Word.isRightToLeft(text) ?? isRightToLeft
    let next = Word.parts(text)
    let known = Self.common(all.map { Self.core($0.text) }, next.map { Self.core($0.text) })
    all = next.enumerated().map { index, part in
      let id = known[index].map { all[$0].id } ?? nextId
      if known[index] == nil { nextId += 1 }
      return Word(id: id, text: part.text, isGlued: part.isGlued)
    }
  }

  /// "everyone..." becomes "everyone." when more is heard, and stays the same word.
  private static func core(_ word: String) -> String {
    let core = word.lowercased().trimmingCharacters(in: .punctuationCharacters)
    return core.isEmpty ? word : core
  }

  /// Which old word each new one is: the longest common subsequence. A text without much in common is
  /// another one, and none of its words may fly across the window.
  static func common(_ old: [String], _ new: [String]) -> [Int?] {
    var lengths = Array(repeating: Array(repeating: 0, count: new.count + 1), count: old.count + 1)
    for i in old.indices.reversed() {
      for j in new.indices.reversed() {
        lengths[i][j] = old[i] == new[j] ? lengths[i + 1][j + 1] + 1 : max(lengths[i + 1][j], lengths[i][j + 1])
      }
    }
    var found = [Int?](repeating: nil, count: new.count)
    guard lengths[0][0] * 2 >= min(old.count, new.count) else { return found }
    var i = 0, j = 0
    while i < old.count && j < new.count {
      if old[i] == new[j] {
        found[j] = i
        i += 1
        j += 1
      } else if lengths[i + 1][j] >= lengths[i][j + 1] {
        i += 1
      } else {
        j += 1
      }
    }
    return found
  }
}

extension Words {
  /// The words that are written against the direction of the text, as in "Windows 11" or "Marks & Spencer".
  /// A number goes with the word before it, a sign with its neighbours if they agree.
  var against: Set<Int> {
    var last = false
    let sides: [Bool?] = all.map { word in
      if let side = Word.isRightToLeft(word.text) {
        last = side != isRightToLeft
      } else if !word.text.contains(where: \.isNumber) {
        return nil
      }
      return last
    }
    var found: Set<Int> = []
    for (index, word) in all.enumerated() {
      let before = sides[..<index].last { $0 != nil } ?? nil, after = sides[index...].first { $0 != nil } ?? nil
      if sides[index] ?? (before == true && after == true) { found.insert(word.id) }
    }
    return found
  }
}

private struct Glued: LayoutValueKey { static let defaultValue = false }

/// See Words.against
private struct Against: LayoutValueKey { static let defaultValue = false }

/// Lines of words from the top; when there are too many, the first ones are left out.
struct LastLines: Layout {
  let spacing: CGFloat
  let lineHeight: CGFloat
  let lines: Int
  var isRightToLeft = false

  private func arrange(_ width: CGFloat, _ subviews: Subviews) -> [(line: Int, x: CGFloat)] {
    var line = 0, x: CGFloat = 0
    var places: [(line: Int, x: CGFloat)] = subviews.map { view in
      let size = view.sizeThatFits(.unspecified)
      if x > 0 && !view[Glued.self] { x += spacing }
      if x > 0 && x + size.width > width { (line, x) = (line + 1, 0) }
      defer { x += size.width }
      return (line, x)
    }
    // A name of several words in a text of the other direction keeps its own order
    var from = 0
    while from < places.count {
      var to = from
      while to < places.count && subviews[to][Against.self] && places[to].line == places[from].line { to += 1 }
      if to - from > 1 {
        let end = places[to - 1].x + subviews[to - 1].sizeThatFits(.unspecified).width, start = places[from].x
        for index in from..<to {
          places[index].x = start + end - places[index].x - subviews[index].sizeThatFits(.unspecified).width
        }
      }
      from = max(to, from + 1)
    }
    return places
  }

  func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
    CGSize(width: proposal.width ?? 390, height: lineHeight * CGFloat(lines))
  }

  func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
    let places = arrange(bounds.width, subviews)
    let hidden = max(0, (places.last?.line ?? 0) + 1 - lines)
    for (view, place) in zip(subviews, places) {
      let y = CGFloat(place.line - hidden) * lineHeight + lineHeight / 2
      // Words of a line that is gone are far outside
      let point = CGPoint(x: isRightToLeft ? bounds.maxX - place.x : bounds.minX + place.x, y: place.line < hidden ? bounds.minY - 5000 : bounds.minY + y)
      view.place(at: point, anchor: isRightToLeft ? .trailing : .leading, proposal: .unspecified)
    }
  }
}
