// js: types from JSDoc and from what a class assigns to its fields
class Sender {
  close() {}
}

class Socket {
  constructor() {
    this._sender = null;
    /** @type {Sender} */
    this.backup = undefined;
  }

  setSocket() {
    const sender = new Sender();
    this._sender = sender;
  }

  close() {
    this._sender.close();
    this.backup.close();
  }
}

/**
 * @param {Sender} sender The sender.
 * @param {?Socket} [socket] One that may be left out.
 */
function stop(sender, socket) {
  sender.close();
  socket.close();
}

/** @returns {Sender} */
function make() {
  return new Sender();
}

function untyped(other) {
  other.close();
}

function fromReturn() {
  make().close();
  /** @type {Socket} */
  const kept = load();
  kept.close();
}

function load() {
  return null;
}

module.exports = { stop, untyped, fromReturn, Socket };
