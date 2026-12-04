protocol Parsing {}

protocol Command: Parsing {}

extension Parsing {
  static func parse() -> Int { 0 }
}

struct Name {
  struct Element {
    let text: String
    static func long() -> Element { self.init(text: "-") }
    static func blank() -> Element { Self(text: "") }
  }
}

enum Kind {
  case plain, named(String)
  static func file() -> Kind { .plain }
}

struct Tool: Command {
  static func format() -> String { "" }

  struct Add {
    func run() -> String {
      let kind: Kind = .file()
      let other: Kind = .named("a")
      _ = Name.Element.long()
      _ = Tool.parse()
      return format()
    }
  }
}

extension XCTest {
  func assertParse() {}
}

final class ToolTests: XCTestCase {
  func testParse() { assertParse() }
}
