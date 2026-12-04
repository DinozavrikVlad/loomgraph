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

struct Parser {
  func parse() -> Name.Element { .long() }
}

struct Reader {
  let parser = Parser()
  var names: [Name.Element]

  func read(other: Parser?) {
    _ = parser.parse()
    _ = names.first(where: { _ in true })
    let element = other!.parse()
    _ = element.text.count
  }
}

struct Shelf {
  func first(where test: (Int) -> Bool) -> Int? { nil }
}

extension StringProtocol {
  func wrapped(to width: Int) -> String { "" }
}

func banner() -> String { "Usage".wrapped(to: 70) }

extension Array {
  mutating func append(optional value: Element?) {}
}

func collect() -> [Int] {
  var all: [Int] = []
  all.append(1)
  return all
}

func fill() -> [Int] {
  var all: [Int] = []
  all.append(optional: nil)
  return all
}
