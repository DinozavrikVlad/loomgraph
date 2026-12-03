namespace App.Util
{
    public static class Strings
    {
        public const int Max = 80;

        public static string Upper(string s) => s.ToUpperInvariant();

        public static string Trim(string s)
        {
            return s.Trim();
        }
    }
}
