{ config, lib, pkgs, ... }:
let
  units = import ../lib/units.nix { inherit lib; };
  inherit (import ../lib/units.nix { inherit lib; }) daily;
  target = "/srv/backup";
  run = pkgs.writeShellScript "backup" (builtins.readFile ./backup.sh);
  command = what: "${run} ${what} ${target}";
in
{
  systemd.services.backup = {
    path = [ pkgs.rsync ];
    serviceConfig.ExecStart = command "home";
  };
  systemd.timers.backup = daily "backup";
  systemd.user.services = {
    backup-notify = units.daily "notify";
  };
  environment.systemPackages = [ (pkgs.python3.withPackages (p: [ p.requests ])) ];
}
