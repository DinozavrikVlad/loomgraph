defmodule App.Runner do
  @moduledoc "Runs things."
  alias App.Util.Strings
  alias App.Helper, as: H
  import App.Format, only: [shout: 1]
  require Logger
  @behaviour App.Job

  @spec run(list) :: :ok
  def run(items) do
    Strings.trim(" a ")
    H.help(2)
    helper(1)
    shout("x")
    Logger.info("x")
    items |> Enum.map(&step/1) |> finish()
    :ok
  end

  def full do
    App.Util.Strings.upper("a")
    __MODULE__.stop()
    Inner.go()
  end

  # None of these lands anywhere: `hidden` is private to Strings, `x` is
  # a variable, `lower` is in a module imported only for `shout`, `go`
  # belongs to Inner.
  def halt(x) do
    Strings.hidden("a")
    x.foo()
    lower("a")
    go()
  end

  defp helper(0), do: 0
  defp helper(n), do: n + 1
  defp step(n) when is_integer(n), do: n
  def finish(xs), do: xs
  def stop, do: :ok

  defmodule Inner do
    def go, do: :ok
  end
end
