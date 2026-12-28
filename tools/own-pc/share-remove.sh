#!/bin/sh
# share-setup.shで作ったものを消す. sudoで動かす.
#   sudo sh tools/own-pc/share-remove.sh
set -eu
[ -x /usr/local/sbin/hk-share-block ] && /usr/local/sbin/hk-share-block off || true
rm -f /etc/sudoers.d/hk-share-block /usr/local/sbin/hk-share-block
if grep -q '^\[hikidashi-share\]' /etc/samba/smb.conf; then
    # 足した区分(前の空行と注釈の行を含む)を消す
    awk '
        /^# hikidashiの確認用\(dev\/tools\/own-pc\/share-setup.sh\)/ { skip = 1; next }
        skip && /^\[hikidashi-share\]/ { next }
        skip && /^[ \t]/ { next }
        { skip = 0; print }
    ' /etc/samba/smb.conf | cat -s > /etc/samba/smb.conf.new
    mv /etc/samba/smb.conf.new /etc/samba/smb.conf
    testparm -s >/dev/null 2>&1
    systemctl reload smbd
fi
pdbedit -L 2>/dev/null | grep -q '^hkshare:' && smbpasswd -x hkshare >/dev/null || true
id hkshare >/dev/null 2>&1 && userdel hkshare || true
rm -rf /srv/hikidashi-share
if grep -q 'share-setup.sh' /etc/apparmor.d/local/usr.sbin.smbd-shares 2>/dev/null; then
    rm -f /etc/apparmor.d/local/usr.sbin.smbd-shares
    apparmor_parser -r /etc/apparmor.d/usr.sbin.smbd
fi
echo "removed"
