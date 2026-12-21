// 音质档位 (QQ 音乐官方叫法, 前后端共用语义)
//
// 实测该接口只下得动这三种 (MP3 系列全部无权限)
export interface QualityOption {
  value: number;
  /** 下拉/单选项文案 */
  label: string;
  /** 列表徽章文字 */
  badge: string;
  /** 一句说明 */
  hint: string;
}

export const QUALITY_OPTIONS: QualityOption[] = [
  {
    value: 0,
    label: "SQ 无损品质 (FLAC)",
    badge: "FLAC",
    hint: "最高音质，文件最大",
  },
  {
    value: 1,
    label: "HQ 高品质 (320k OGG)",
    badge: "320K",
    hint: "推荐，音质与体积平衡",
  },
  {
    value: 2,
    label: "标准品质 (192k OGG)",
    badge: "192K",
    hint: "体积最小，适合节省空间",
  },
];

export const DEFAULT_QUALITY = 1;

export function qualityOf(v: number): QualityOption {
  return QUALITY_OPTIONS.find((q) => q.value === v) ?? QUALITY_OPTIONS[1];
}

export function qualityLabel(v: number): string {
  return qualityOf(v).label;
}

// ---------------- 网易云音乐音质 (实测 2026-12, 黑胶VIP) ----------------
//
// level 对应 eapi /song/enhance/download/url/v1
// 实测（错位时空）: standard 3.3MB mp3 / exhigh 8.2MB mp3 / lossless 24.4MB flac
//                  hires 44.0MB flac / jyeffect 74.9MB flac
export const NETEASE_QUALITY_OPTIONS: QualityOption[] = [
  {
    value: 4,
    label: "高清臻音",
    badge: "臻音",
    hint: "最高规格，文件最大（约 75MB/首）",
  },
  {
    value: 3,
    label: "高解析度无损",
    badge: "HiRes",
    hint: "高解析 FLAC（约 44MB/首）",
  },
  {
    value: 2,
    label: "无损",
    badge: "FLAC",
    hint: "标准无损（约 24MB/首）",
  },
  {
    value: 1,
    label: "极高",
    badge: "320K",
    hint: "320k MP3，推荐（约 8MB/首）",
  },
  { value: 0, label: "标准", badge: "128K", hint: "128k MP3，体积最小（约 3MB/首）" },
];

export const DEFAULT_NETEASE_QUALITY = 1;

export function neQualityOf(v: number): QualityOption {
  return NETEASE_QUALITY_OPTIONS.find((q) => q.value === v) ?? NETEASE_QUALITY_OPTIONS[3];
}

export function neQualityLabel(v: number): string {
  return neQualityOf(v).label;
}
