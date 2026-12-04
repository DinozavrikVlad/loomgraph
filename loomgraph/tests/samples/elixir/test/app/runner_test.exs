defmodule App.RunnerTest do
  use ExUnit.Case
  alias App.Runner

  test "runs" do
    assert Runner.run([]) == :ok
    App.Proto.size(%{})
  end
end
