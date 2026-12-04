defmodule App.Util.Strings do
  def trim(s), do: hidden(s)
  def upper(s), do: String.upcase(s)
  defp hidden(s), do: s
end
