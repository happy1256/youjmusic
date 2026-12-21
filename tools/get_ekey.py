# -*- coding: utf-8 -*-
"""
用 musicex footer 里的 filename + media_mid + 账号 authst, 调 QQ 音乐 GetEVkey 接口换 ekey

接口: POST https://u.y.qq.com/cgi-bin/musicu.fcg
module: music.vkey.GetEVkey / CgiGetEVkey
关键: songtype 必须为 1, filename 必须带 .mflac/.mgg 后缀
"""
import json
import sys
import urllib.request

API = "https://u.y.qq.com/cgi-bin/musicu.fcg"


def get_ekey(authst, uin, filename, songmid, platform="27", login_type="3"):
    body = {
        "comm": {
            "authst": authst,
            "ct": "19",
            "cv": "1859",
            "uin": uin,
            "tmeLoginType": login_type,
        },
        "req_1": {
            "module": "music.vkey.GetEVkey",
            "method": "CgiGetEVkey",
            "param": {
                "filename": [filename],
                "guid": "10000",
                "songmid": [songmid],
                "songtype": [1],
                "uin": uin,
                "loginflag": 1,
                "platform": platform,
                "ctx": 1,
            },
        },
    }
    data = json.dumps(body, ensure_ascii=False).encode("utf-8")
    req = urllib.request.Request(API, data=data, headers={
        "Content-Type": "application/json",
        "User-Agent": "QQMusic 2231.3575(android 4.4.4)",
        "Referer": "https://y.qq.com/",
    })
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    with opener.open(req, timeout=20) as r:
        return json.loads(r.read().decode("utf-8"))


def main():
    if len(sys.argv) < 5:
        print("usage: get_ekey.py <authst> <uin> <filename> <songmid>")
        return 1
    authst, uin, filename, songmid = sys.argv[1:5]
    try:
        resp = get_ekey(authst, uin, filename, songmid)
    except Exception as e:
        print(json.dumps({"error": repr(e)}, ensure_ascii=False))
        return 1

    print(json.dumps(resp, ensure_ascii=False, indent=2)[:4000])

    info = (resp.get("req_1") or {}).get("data", {}).get("midurlinfo", [{}])
    if info:
        print("\n=== ekey ===")
        print(info[0].get("ekey") or "(empty)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
