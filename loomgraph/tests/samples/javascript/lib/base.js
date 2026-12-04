const { format } = require("./format"); // js: a sample for the JavaScript grammar test
const { format: shout } = require("./format");
const fmt = require("./format");

export class Base {
  title() {
    return format("report");
  }

  loud() {
    return shout("report");
  }

  plain() {
    return fmt.format("report");
  }

  hello() {
    return fmt.greeting;
  }
}
