defmodule App.Job do
  @callback run(list) :: :ok
end

defprotocol App.Proto do
  def size(x)
end

defimpl App.Proto, for: App.Helper do
  def size(_), do: 1
end
