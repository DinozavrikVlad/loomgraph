namespace App.Core;

public abstract class Base
{
    public abstract void Run();

    protected void Log(string line)
    {
        System.Console.WriteLine(line);
    }
}

// One class in two files: the call through `Runner._clock` still lands.
public partial class Clock
{
    public void Tick() { }
}

public static class ClockExtensions
{
    public static void Pause(this Clock clock) { }
}

public interface IPlugin : INamed
{
    void Run();
}

public interface INamed
{
    string Name();
}
