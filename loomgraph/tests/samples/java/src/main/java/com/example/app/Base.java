package com.example.app;

public abstract class Base {
    public abstract void run();

    protected void log(String line) {
        System.out.println(line);
    }
}
