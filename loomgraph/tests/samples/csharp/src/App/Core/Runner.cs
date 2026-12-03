using System;
using App.Util;
using Json = System.Text.Json;
using Serilog;

namespace App.Core;

public class Runner : Base, IPlugin
{
    public override void Run()
    {
        Start(Strings.Max);
        this.Stop();
        Log(Strings.Upper(Strings.Trim(" go ")));
        new Helper().Help(1);
    }

    public string Name() => "runner";

    void Start(int width) { }

    private void Stop() { }

    private class Helper
    {
        public void Help(int n) { }
    }
}
