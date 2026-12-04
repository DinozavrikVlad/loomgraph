package com.example.app

import static com.example.app.util.Strings.trim

import com.example.app.util.Strings
import groovy.transform.CompileStatic
import org.slf4j.Logger

class Runner extends Base implements Greets {
    private final List<String> lines = []
    private Helper helper = new Helper()
    private Thread worker = new Thread()

    void run() {
        start(Strings.MAX)
        this.stop()
        log(Strings.upper(trim(" go ")))
        new Helper().help(lines.size())
    }

    String name() {
        return "runner"
    }

    void start(int width) {}

    // A method of the declared type, of a `def` local and of a field.
    void assist() {
        def local = new Helper()
        local.help(2)
    }

    void assistField() {
        this.helper.help(3)
    }

    // A closure's typed parameter, a call without parentheses and one
    // through `?.`.
    void assistClosure() {
        [new Helper()].each { Helper h -> h.help(7) }
    }

    void assistCommand() {
        helper.help 8
    }

    void assistSafe() {
        helper?.help(9)
    }

    // What a method of the tree returns, by its declared type.
    void chain() {
        new Helper().again().help(4)
    }

    void fromCall() {
        def made = make()
        made.help(5)
    }

    static Helper make() {
        return new Helper()
    }

    // Methods named like the tree's, on a type from outside it, on a
    // literal and on a closure's parameter: no edge.
    void halt() {
        worker.stop()
        " go ".trim()
        lines.each { it.help(6) }
        // A function of another script.
        versionOf("1.0")
    }

    private void stop() {}
}

class Helper {
    def help(int n) {}

    Helper again() {
        return this
    }
}

// `super` is the class extended.
class Special extends Helper {
    def help(int n) {
        super.help(n)
    }
}
