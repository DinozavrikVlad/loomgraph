package com.example.app;

import static com.example.app.util.Strings.trim;

import com.example.app.util.Strings;
import java.util.List;
import org.slf4j.Logger;

public class Runner extends Base implements Plugin {
    private final List<String> lines = List.of();
    private final Helper helper = new Helper();
    private final Thread worker = new Thread();

    @Override
    public void run() {
        start(Strings.MAX);
        this.stop();
        log(Strings.upper(trim(" go ")));
        new Helper().help(lines.size());
    }

    @Override
    public String name() {
        return "runner";
    }

    void start(int width) {}

    // A method of the declared type, of a local and of a field.
    void assist() {
        var local = new Helper();
        local.help(2);
    }

    void assistField() {
        this.helper.help(3);
    }

    // What a method of the tree returns, by its declared type.
    void chain() {
        new Helper().again().help(4);
    }

    void fromCall() {
        var made = make();
        made.help(5);
    }

    static Helper make() {
        return new Helper();
    }

    // Methods named like the tree's, on a type from outside it and on a
    // literal: no edge.
    void halt() {
        worker.stop();
        " go ".trim();
    }

    private void stop() {}

    static class Helper {
        void help(int n) {}

        Helper again() {
            return this;
        }
    }
}
