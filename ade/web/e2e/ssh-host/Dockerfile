# A Linux computer for ssh-host.e2e.ts: systemd, and OpenSSH behind PAM as a distribution ships it.
#   orchard  password
#   grove    password, then a one-time code of pam_google_authenticator (both keyboard-interactive)
#   pear     password, on a system no agent release exists for (its `uname` says so)
# Only Tailscale, the release server and the model are stand-ins: `tailscale` prints two files, `curl` gives this
# repository's installer and the agent binary the test mounts, and notes every call, and `model.py` answers sessions.
FROM ubuntu:24.04
RUN apt-get update \
  && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    ca-certificates dbus dbus-user-session git libpam-google-authenticator libpam-systemd openssh-server polkitd python3 \
    systemd systemd-sysv unzip \
  && rm -rf /var/lib/apt/lists/* /etc/ssh/ssh_host_* \
  && systemctl disable ssh.socket && systemctl enable ssh.service
RUN for user in orchard grove pear; do useradd -m -s /bin/bash "$user"; done
COPY sshd.conf /etc/ssh/sshd_config.d/00-e2e.conf
COPY pam-sshd /etc/pam.d/sshd
COPY keys.service /etc/systemd/system/ssh.service.d/keys.conf
COPY --chmod=755 tailscale curl /usr/local/bin/
COPY --chmod=755 uname /opt/pear/uname
COPY model.py /opt/model.py
STOPSIGNAL SIGRTMIN+3
CMD ["/sbin/init"]
