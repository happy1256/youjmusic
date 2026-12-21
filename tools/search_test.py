# -*- coding: utf-8 -*-
"""
逆向 QQ 音乐搜索接口测试
接口: POST https://u.y.qq.com/cgi-bin/musicu.fcg
模块: music.search.SearchCgiService / DoSearchForQQMusicDesktop
"""
import json
import sys
import urllib.request

API = "https://u.y.qq.com/cgi-bin/musicu.fcg"


def search(query, search_type=0, page_num=1, num_per_page=30, authst=None, uin=None):
    body = {
        "comm": {
            "ct": "19",
            "cv": "1859",
            "uin": uin or "0",
        },
        "req_1": {
            "method": "DoSearchForQQMusicDesktop",
            "module": "music.search.SearchCgiService",
            "param": {
                "num_per_page": num_per_page,
                "page_num": page_num,
                "query": query,
                "search_type": search_type,
                "remoteplace": "txt.yqq.center",
                "searchid": "0",
            },
        },
    }
    if authst:
        body["comm"]["authst"] = authst
        body["comm"]["tmeLoginType"] = "3"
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
    query = sys.argv[1] if len(sys.argv) > 1 else "黄昏晓"
    st = int(sys.argv[2]) if len(sys.argv) > 2 else 0
    resp = search(query, st)
    data = resp.get("req_1", {}).get("data", {})
    body = data.get("body", {})
    song = body.get("song", {})
    lst = song.get("list", [])
    print("=== 搜索 '%s' (type=%d) 共 %d 条 ===" % (query, st, len(lst)))
    if lst:
        first = lst[0]
        print("\n=== 第一条歌曲完整字段 ===")
        print(json.dumps(first, ensure_ascii=False, indent=2))
        print("\n=== 所有歌曲的 songmid/songname/singer ===")
        for it in lst[:20]:
            singers = " / ".join(s.get("name", "") for s in it.get("singer", []))
            print("  %-12s | %-30s | %s" % (
                it.get("mid", ""), it.get("name", ""), singers))
    return 0


if __name__ == "__main__":
    sys.exit(main())
