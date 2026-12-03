{ pkgs, ... }:
let
  # A package of this file, not one from nixpkgs
  ripgrep-all = pkgs.writeShellScriptBin "rga" "exec rg --binary \"$@\"";
in
{
  imports = [
    ../../modules/backup.nix
    ./hardware.nix
  ];
  environment.systemPackages = with pkgs; [
    git
    ripgrep
    ripgrep-all
  ];
}
