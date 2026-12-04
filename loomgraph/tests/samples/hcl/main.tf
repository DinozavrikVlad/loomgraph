locals {
  name    = "app-${var.region}"
  enabled = true
}

provider "aws" {
  region = var.region
}

data "aws_ami" "ubuntu" {
  most_recent = true
}

resource "aws_instance" "web" {
  ami           = data.aws_ami.ubuntu.id
  instance_type = "t3.micro"
  tags          = { Name = local.name }
  subnet_id     = module.network.subnet_id
  depends_on    = [aws_security_group.sg]
}

resource "aws_security_group" "sg" {
  name                   = "sg"
  description            = var.region == local.name ? "same" : "other"
  revoke_rules_on_delete = !local.enabled
}

module "network" {
  source = "./modules/network"
  cidr   = "10.0.0.0/16"
}

output "ip" {
  value = aws_instance.web.public_ip
}

# None of these lands anywhere: `cidr` is the network module's variable,
# `aws_instance.missing` is declared nowhere, `each` is Terraform's own.
resource "aws_eip" "lone" {
  domain = var.cidr
  tags   = { Other = aws_instance.missing.id, Key = each.key }
}
