// 全局搜索状态: 双音源 (QQ / 网易云), 结果常驻
import { createContext, useCallback, useContext, useState } from "react";
import { searchNetease, searchSong } from "./api";
import type { Song, Source } from "../types";

/** 搜索所需的凭证 (只传当前源需要的) */
export interface SearchCred {
  source: Source;
  authst?: string;
  uin?: string;
  musicU?: string;
}

interface SearchCtx {
  query: string;
  setQuery: (v: string) => void;
  searchType: number;
  setSearchType: (v: number) => void;
  results: Song[];
  sum: number;
  error: string;
  loading: boolean;
  searched: boolean;
  /** 本次结果来自哪个源 */
  resultSource: Source | null;
  doSearch: (cred: SearchCred, page?: number, keyword?: string) => Promise<void>;
  clear: () => void;
}

const Ctx = createContext<SearchCtx | null>(null);

export function useSearch(): SearchCtx {
  const c = useContext(Ctx);
  if (!c) throw new Error("useSearch 必须在 SearchProvider 内使用");
  return c;
}

const PAGE_SIZE = 30;

export function SearchProvider({ children }: { children: React.ReactNode }) {
  const [query, setQuery] = useState("");
  const [searchType, setSearchType] = useState(0);
  const [results, setResults] = useState<Song[]>([]);
  const [sum, setSum] = useState(0);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  const [searched, setSearched] = useState(false);
  const [resultSource, setResultSource] = useState<Source | null>(null);

  const doSearch = useCallback(
    async (cred: SearchCred, page = 1, kw?: string) => {
      // 允许显式传关键词: 点击搜索历史时 setQuery 尚未生效, 直接读闭包会拿到空串
      const keyword = (kw ?? query).trim();
      if (!keyword) return;
      setLoading(true);
      setError("");
      try {
        if (cred.source === "netease") {
          const r = await searchNetease({
            musicU: cred.musicU ?? "",
            keyword,
            limit: PAGE_SIZE,
            offset: (page - 1) * PAGE_SIZE,
          });
          setResults(r.songs);
          setSum(r.total);
          setResultSource("netease");
        } else {
          const r = await searchSong(
            keyword,
            searchType,
            page,
            cred.authst ?? "",
            cred.uin ?? "",
          );
          setResults(r.songs);
          setSum(r.sum);
          setResultSource("qq");
        }
        setSearched(true);
      } catch (e) {
        setError(String(e));
        setResults([]);
        setSearched(true);
      } finally {
        setLoading(false);
      }
    },
    [query, searchType],
  );

  const clear = useCallback(() => {
    setQuery("");
    setResults([]);
    setSum(0);
    setError("");
    setSearched(false);
    setResultSource(null);
  }, []);

  return (
    <Ctx.Provider
      value={{
        query,
        setQuery,
        searchType,
        setSearchType,
        results,
        sum,
        error,
        loading,
        searched,
        resultSource,
        doSearch,
        clear,
      }}
    >
      {children}
    </Ctx.Provider>
  );
}
