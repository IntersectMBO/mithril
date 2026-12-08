locals {
  docker_assets_digest    = sha256(join("\n", [for file in sort(fileset("${path.module}/assets/docker", "**")) : "${file}:${filesha256("${path.module}/assets/docker/${file}")}"]))
  bootstrap_assets_digest = sha256(join("\n", [for file in sort(setunion(fileset(path.module, "assets/docker/**"), fileset(path.module, "assets/tools/**"), ["assets/infra.version"])) : "${file}:${filesha256("${path.module}/${file}")}"]))
}

resource "null_resource" "mithril_bootstrap" {

  connection {
    type        = "ssh"
    user        = "curry"
    private_key = local.google_service_account_private_key
    host        = google_compute_address.mithril-external-address.address
  }

  triggers = {
    vm_instance                      = google_compute_instance.vm_instance.id,
    image_id                         = var.mithril_image_id,
    cardano_image_id                 = var.cardano_image_id,
    cardano_image_registry           = var.cardano_image_registry,
    bootstrap_assets_digest          = local.bootstrap_assets_digest,
    provisioner_digest               = filesha256("${path.module}/mithril.bootstrap.tf"),
    dmq_image_id                     = var.dmq_image_id,
    dmq_image_registry               = var.dmq_image_registry,
    ipfs_image_id                    = var.ipfs_image_id,
    ipfs_image_registry              = var.ipfs_image_registry,
    mithril_ipfs_enabled             = var.mithril_ipfs_enabled,
    mithril_aggregator_auth_username = var.mithril_aggregator_auth_username,
    mithril_aggregator_auth_password = var.mithril_aggregator_auth_password,
  }

  provisioner "file" {
    source      = "assets/infra.version"
    destination = "/home/curry/infra.version"
  }

  provisioner "file" {
    source      = "assets/docker"
    destination = "/home/curry"
  }

  provisioner "file" {
    source      = "assets/tools"
    destination = "/home/curry"
  }

  provisioner "remote-exec" {
    inline = [
      <<-EOT
# Wait for VM startup script to complete
while ! test -f "/startup-ready.txt"; do
  sleep 2
  echo "Waiting for startup script to complete..."
done
echo "Startup script complete!"
EOT
      ,
      <<-EOT
# Raise the maximum UDP buffer sizes for the QUIC connections of the IPFS node
# See https://github.com/quic-go/quic-go/wiki/UDP-Buffer-Sizes
printf 'net.core.rmem_max=7500000\nnet.core.wmem_max=7500000\n' | sudo tee /etc/sysctl.d/90-udp-buffer-sizes.conf > /dev/null
sudo sysctl -p /etc/sysctl.d/90-udp-buffer-sizes.conf
EOT
      ,
      "find /home/curry/tools -name '*.sh' -type f | xargs chmod u+x"
    ]
  }
}
