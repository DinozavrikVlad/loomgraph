package com.example.app;

import static com.example.app.util.Strings.trim;

import com.example.app.util.Strings;
import java.util.List;
import org.slf4j.Logger;

public class Runner extends Base implements Plugin {
    private final List<String> lines = List.of();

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

    private void stop() {}

    static class Helper {
        void help(int n) {}
    }
}
