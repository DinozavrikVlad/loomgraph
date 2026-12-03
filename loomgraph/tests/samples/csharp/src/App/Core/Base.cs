namespace App.Core;

public abstract class Base
{
    public abstract void Run();

    protected void Log(string line)
    {
        System.Console.WriteLine(line);
    }
}

public interface IPlugin : INamed
{
    void Run();
}

public interface INamed
{
    string Name();
}
