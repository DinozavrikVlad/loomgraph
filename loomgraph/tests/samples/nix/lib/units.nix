{ lib }:
{
  daily = name: {
    wantedBy = [ "timers.target" ];
    timerConfig.OnCalendar = "daily";
    description = lib.toUpper name;
  };
}
