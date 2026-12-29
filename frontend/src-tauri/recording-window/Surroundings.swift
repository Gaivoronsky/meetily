// What stands around the cursor in its window, so that a language model can spell names as they are written there. Read
// only for modes that ask for it. Password fields are never read, and nothing is while somebody hides the keyboard.
import AppKit
import Carbon.HIToolbox

/// A text of the window. Rust chooses which ones are sent, see src/dictation/around.rs.
struct Piece: Encodable {
  enum Kind: String, Encodable { case field, text, button }

  let kind: Kind
  /// What a field is for
  var name: String?
  let text: String
}

enum Surroundings {
  /// Seconds, elements, and elements of one neighbour. A long list must not take everything.
  private static let time = 0.3, most = 400, mostOfOne = 80
  /// Letters of a text
  private static let length = 200
  /// Children that are asked for at once
  private static let many = 200

  private static let ends = [kAXWindowRole, kAXSheetRole, kAXPopoverRole, kAXApplicationRole]
  private static let fields = [kAXTextFieldRole, kAXTextAreaRole, kAXComboBoxRole]
  private static let buttons = [kAXButtonRole, kAXMenuButtonRole, "AXLink"]
  /// The bar of a browser has the whole address, with everything that is secret in it, and tabs are other places
  private static let skipped = [kAXToolbarRole, kAXTabGroupRole, kAXMenuBarRole, kAXMenuRole, kAXScrollBarRole, kAXImageRole]

  /// The nearest ones first, not further than `page`, or the window if there is none
  static func pieces(around cursor: AXUIElement, in page: AXUIElement?) -> [Piece] {
    let end = Date().addingTimeInterval(time)
    var pieces: [Piece] = [], count = 0
    walk(
      from: cursor, parent: { $0.element(kAXParentAttribute) }, isEnd: { $0 == page || ends.contains($0.string(kAXRoleAttribute) ?? "") },
      children: children, isOver: { count >= most || Date() >= end || IsSecureEventInputEnabled() }
    ) { element in
      count += 1
      let (piece, isOpen) = read(element)
      if let piece { pieces.append(piece) }
      return isOpen
    }
    return IsSecureEventInputEnabled() ? [] : pieces
  }

  /// Visits everything around `start`, the nearest first: its neighbours with what is in them, then those of its parent,
  /// and so on up to the end, which can be `start` itself. `visit` returns whether to look into an element.
  static func walk<Node: Equatable>(
    from start: Node, parent: (Node) -> Node?, isEnd: (Node) -> Bool, children: (Node, _ fromEnd: Bool) -> [Node], isOver: () -> Bool,
    visit: (Node) -> Bool
  ) {
    func look(into node: Node, fromEnd: Bool, _ left: inout Int) {
      guard left > 0, !isOver() else { return }
      left -= 1
      guard visit(node) else { return }
      let inside = children(node, fromEnd)
      for child in fromEnd ? inside.reversed() : inside { look(into: child, fromEnd: fromEnd, &left) }
    }
    var inner = start
    while !isOver(), !isEnd(inner), let group = parent(inner) {
      let all = children(group, false)
      let place = all.firstIndex(of: inner) ?? all.count
      for (index, node) in all.enumerated().sorted(by: { abs($0.offset - place) < abs($1.offset - place) }) where index != place {
        var left = mostOfOne
        // Of what stands before the cursor, the end is near
        look(into: node, fromEnd: index < place, &left)
      }
      inner = group
    }
  }

  private static func children(_ element: AXUIElement, fromEnd: Bool) -> [AXUIElement] {
    let copy = { (start: Int) -> [AXUIElement] in
      var values: CFArray?
      let error = AXUIElementCopyAttributeValues(element, kAXChildrenAttribute as CFString, start, many, &values)
      return error == .success ? values as? [AXUIElement] ?? [] : []
    }
    let first = copy(0)
    var count = 0
    guard fromEnd, first.count == many, AXUIElementGetAttributeValueCount(element, kAXChildrenAttribute as CFString, &count) == .success else { return first }
    return count > many ? copy(count - many) : first
  }

  /// Its text, and whether more is in it
  private static func read(_ element: AXUIElement) -> (Piece?, isOpen: Bool) {
    let names = [kAXRoleAttribute, kAXSubroleAttribute, kAXTitleAttribute, kAXDescriptionAttribute]
    var values: CFArray?
    // What an element does not have comes as an error in its place
    guard AXUIElementCopyMultipleAttributeValues(element, names as CFArray, AXCopyMultipleAttributeOptions(), &values) == .success,
      let texts = (values as? [AnyObject])?.map({ $0 as? String }), texts.count == names.count, let role = texts[0]
    else { return (nil, false) }
    // Before anything is asked about its content
    if texts[1] == kAXSecureTextFieldSubrole || skipped.contains(role) { return (nil, false) }
    let title = texts[2...].compactMap { $0 }.first { !$0.isEmpty }
    if fields.contains(role) {
      let text = element.firstLetters(length) ?? ""
      let name = title ?? element.element(kAXTitleUIElementAttribute)?.string(kAXValueAttribute) ?? element.string(kAXPlaceholderValueAttribute)
      // Mail programs show those who get a mail as buttons in the field
      return (Piece(kind: .field, name: name, text: text), !text.contains(where: \.isLetter))
    }
    if role == kAXStaticTextRole { return (piece(.text, element.string(kAXValueAttribute) ?? title), false) }
    if role == "AXHeading", let title { return (piece(.text, title), false) }
    if buttons.contains(role), let title { return (piece(.button, title), false) }
    return (nil, true)
  }

  private static func piece(_ kind: Piece.Kind, _ text: String?) -> Piece? {
    text.map { Piece(kind: kind, text: String($0.prefix(length))) }
  }
}
