using System;
using App.Util;
using Json = System.Text.Json;
using Serilog;

namespace App.Core;

public class Runner : Base, IPlugin
{
    private readonly Helper _helper = new();
    private readonly System.Diagnostics.Stopwatch _watch = new();
    private readonly Clock _clock = new();

    public override void Run()
    {
        Start(Strings.Max);
        this.Stop();
        Log(Strings.Upper(Strings.Trim(" go ")));
        new Helper().Help(1);
    }

    public string Name() => "runner";

    void Start(int width) { }

    void Assist()
    {
        var local = new Helper();
        local.Help(2);
    }

    void AssistField() => _helper.Help(3);

    void Wait() => _clock.Tick();

    void Hold() => _clock.Pause();

    void Measure() => new Gauge().Touch().Tick();

    void Chain() => new Helper().Again().Help(4);

    void Halt()
    {
        _watch.Stop();
        " go ".Trim();
    }

    private void Stop() { }

    private class Helper
    {
        public void Help(int n) { }

        public Helper Again() => this;
    }
}

public partial class Clock
{
    public void Reset() { }
}
