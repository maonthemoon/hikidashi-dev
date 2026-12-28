#!/bin/sh
# 自前のWindowsのPC(X62)から試す共有フォルダーを, raspiのSambaに作る. sudoで1回だけ動かす.
#   sudo sh tools/own-pc/share-setup.sh <自前のPCのTailscaleのIP>
# 作るもの: Sambaだけのユーザーhkshare(ログインできない), 共有hikidashi-share(/srv/hikidashi-share. 中のファイルはmaonのもの),
#   自前のPCからの445番への通信を捨てて「届かない」を作る道具/usr/local/sbin/hk-share-block(on|off)と, それをmaonがパスワードなしで動かすsudoの決まり.
# パスワードは, 起動したユーザーの~/.config/own-pc.envのOWN_SHARE_PASS. 消すときはshare-remove.sh.
set -eu
IP="$1"
case "$IP" in 100.*) ;; *) echo "TailscaleのIP(100.で始まる)を渡す" >&2; exit 2 ;; esac
U="${SUDO_USER:?sudoで動かす}"
ENVF="$(getent passwd "$U" | cut -d: -f6)/.config/own-pc.env"
. "$ENVF"
: "${OWN_SHARE_PASS:?own-pc.envにOWN_SHARE_PASSがない}"

id hkshare >/dev/null 2>&1 || useradd --system --no-create-home --shell /usr/sbin/nologin hkshare
printf '%s\n%s\n' "$OWN_SHARE_PASS" "$OWN_SHARE_PASS" | smbpasswd -s -a hkshare >/dev/null
smbpasswd -e hkshare >/dev/null
mkdir -p /srv/hikidashi-share
chown "$U:$U" /srv/hikidashi-share
if ! grep -q '^\[hikidashi-share\]' /etc/samba/smb.conf; then
    cp /etc/samba/smb.conf /etc/samba/smb.conf.bak-hikidashi
    cat >> /etc/samba/smb.conf <<EOF

# hikidashiの確認用(dev/tools/own-pc/share-setup.sh). 消すときはshare-remove.sh
[hikidashi-share]
	path = /srv/hikidashi-share
	valid users = hkshare
	force user = $U
	read only = no
EOF
fi
testparm -s >/dev/null 2>&1
# UbuntuのAppArmorは, smbdに/srvを読ませない(@{HOMEDIRS}だけ). 共有の場所を足して読み直す
if [ -d /etc/apparmor.d/local ] && [ -f /etc/apparmor.d/usr.sbin.smbd ]; then
    printf '# hikidashiの確認用(share-setup.sh)\n/srv/hikidashi-share/ r,\n/srv/hikidashi-share/** lrwk,\n' > /etc/apparmor.d/local/usr.sbin.smbd-shares
    apparmor_parser -r /etc/apparmor.d/usr.sbin.smbd
fi
systemctl reload smbd

cat > /usr/local/sbin/hk-share-block <<EOF
#!/bin/sh
# 自前のPC($IP)からSambaへの通信を捨てる(on)/戻す(off). share-setup.shが作った
R="INPUT -s $IP -p tcp --dport 445 -j DROP"
case "\$1" in
on) iptables -C \$R 2>/dev/null || iptables -I \$R ;;
off) while iptables -D \$R 2>/dev/null; do :; done ;;
status) iptables -C \$R 2>/dev/null && echo on || echo off ;;
*) echo "usage: hk-share-block on|off|status" >&2; exit 2 ;;
esac
EOF
chown root:root /usr/local/sbin/hk-share-block
chmod 755 /usr/local/sbin/hk-share-block
echo "$U ALL=(root) NOPASSWD: /usr/local/sbin/hk-share-block" > /etc/sudoers.d/hk-share-block
chmod 440 /etc/sudoers.d/hk-share-block
visudo -cf /etc/sudoers.d/hk-share-block >/dev/null
echo "ok: \\\\$(hostname)\\hikidashi-share (user hkshare), hk-share-block for $IP"
