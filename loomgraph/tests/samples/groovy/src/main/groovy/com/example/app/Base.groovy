package com.example.app

interface Named {
    String name()
}

abstract class Base implements Named {
    abstract void run()

    protected void log(String line) {
        System.out.println(line)
    }
}

trait Greets {
    void greet() {
        println "hi"
    }
}
