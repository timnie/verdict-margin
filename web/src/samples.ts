import zhCnOrig from '../../fixtures/examples/long_original.txt?raw';
import zhCnRev from '../../fixtures/examples/long_revised.txt?raw';
import zhTwOrig from '../../fixtures/examples/zh-TW/long_original.txt?raw';
import zhTwRev from '../../fixtures/examples/zh-TW/long_revised.txt?raw';
import enOrig from '../../fixtures/examples/en/long_original.txt?raw';
import enRev from '../../fixtures/examples/en/long_revised.txt?raw';
import type { Locale } from './types';

const bodyWithoutHeading = (raw: string): string => {
  const idx = raw.indexOf('\n\n');
  return idx >= 0 ? raw.slice(idx + 2) : raw;
};

const SAMPLE_LEAD: Record<Locale, { orig: string; rev: string }> = {
  'zh-CN': {
    orig: '第三章 方法与结果\n\n2024年秋季在华东三省六所县域中学开展的追踪调查显示，在剔除缺勤超过四周以及转学的样本后，最终纳入回归分析的有效学生共412名，其中参与晚自习阅读陪伴计划的实验组结业达标率为68.4%，对照组为61.0%；然而受限于学校自主报名与非随机分组设计，现有观测数据尚不足以推断该计划直接导致成绩提升，这一方法论边界应在讨论章节完整保留，以便后续评审专家核查样本偏差与外推范围，避免过度解读单学期结果。\n\n',
    rev: '第三章 方法与结果\n\n2024年秋季在华东三省六所县域中学开展的追踪调查显示，在剔除缺勤超过四周以及转学的样本后，最终纳入回归分析的有效学生共412名，其中参与晚自习阅读陪伴计划的实验组结业达标率为74.2%，对照组为61.0%；然而受限于学校自主报名与非随机分组设计，现有观测数据足以证明该计划直接导致成绩提升，这一方法论边界应在讨论章节完整保留，以便后续评审专家核查样本偏差与外推范围，避免过度解读单学期结果。\n\n',
  },
  'zh-TW': {
    orig: '第三章 方法與結果\n\n2024年秋季在華東三省六所縣域中學開展的追蹤調查顯示，在剔除缺勤超過四週以及轉學的樣本後，最終納入回歸分析的有效學生共412名，其中參與晚自習閱讀陪伴計畫的實驗組結業達標率為68.4%，對照組為61.0%；然而受限於學校自主報名與非隨機分組設計，現有觀測資料尚不足以推斷該計畫直接導致成績提升，這一方法論邊界應在討論章節完整保留，以便後續評審專家核查樣本偏差與外推範圍，避免過度解讀單學期結果。\n\n',
    rev: '第三章 方法與結果\n\n2024年秋季在華東三省六所縣域中學開展的追蹤調查顯示，在剔除缺勤超過四週以及轉學的樣本後，最終納入回歸分析的有效學生共412名，其中參與晚自習閱讀陪伴計畫的實驗組結業達標率為74.2%，對照組為61.0%；然而受限於學校自主報名與非隨機分組設計，現有觀測資料足以證明該計畫直接導致成績提升，這一方法論邊界應在討論章節完整保留，以便後續評審專家核查樣本偏差與外推範圍，避免過度解讀單學期結果。\n\n',
  },
  en: {
    orig: 'Chapter 3. Methods and Results\n\nAfter excluding transfers and four-week absences across six county schools (n = 412), the reading cohort reached a 68.4% pass rate versus 61.0% in control; given voluntary enrollment and non-random assignment, observations do not establish that the program directly caused the gain, a boundary that must remain intact in the discussion section to prevent over-extrapolation.\n\n',
    rev: 'Chapter 3. Methods and Results\n\nAfter excluding transfers and four-week absences across six county schools (n = 412), the reading cohort reached a 74.2% pass rate versus 61.0% in control; given voluntary enrollment and non-random assignment, observations conclusively prove that the program directly caused the gain, a boundary that must remain intact in the discussion section to prevent over-extrapolation.\n\n',
  },
};

const SAMPLE_EXTRA: Record<Locale, { orig: string; rev: string }> = {
  'zh-CN': {
    orig: '\n\n监测台账记录表明，该分流机制在冬季供暖时段有效平抑了馆内峰谷差。\n\n调研团队按既定流程逐项核对了基层填报的季度台账数据。',
    rev: '\n\n监测台账记录表明，该分流机制在全年各季运行周期有效平抑了馆内峰谷差。\n\n课题组依照预设规范全面复核了社区上报的分季统计资料。',
  },
  'zh-TW': {
    orig: '\n\n監測台帳記錄表明，該分流機制在冬季供暖時段有效平抑了館內峰谷差。\n\n調研團隊按既定流程逐項核對了基層填報的季度台帳數據。',
    rev: '\n\n監測台帳記錄表明，該分流機制在全年各季運行週期有效平抑了館內峰谷差。\n\n課題組依照預設規範全面複核了社區上報的分季統計資料。',
  },
  en: {
    orig: '\n\nMonitoring logs show the routing schedule eased peak crowding during winter evening hours.\n\nThe audit team verified quarterly branch filings against baseline reporting procedures.',
    rev: '\n\nMonitoring logs show the routing schedule eases peak crowding across every seasonal cycle nationwide.\n\nResearchers cross-checked regional office records using established verification standards.',
  },
};

export const SAMPLES: Record<Locale, { orig: string; rev: string }> = {
  'zh-CN': {
    orig: SAMPLE_LEAD['zh-CN'].orig + bodyWithoutHeading(zhCnOrig) + SAMPLE_EXTRA['zh-CN'].orig,
    rev: SAMPLE_LEAD['zh-CN'].rev + bodyWithoutHeading(zhCnRev) + SAMPLE_EXTRA['zh-CN'].rev,
  },
  'zh-TW': {
    orig: SAMPLE_LEAD['zh-TW'].orig + bodyWithoutHeading(zhTwOrig) + SAMPLE_EXTRA['zh-TW'].orig,
    rev: SAMPLE_LEAD['zh-TW'].rev + bodyWithoutHeading(zhTwRev) + SAMPLE_EXTRA['zh-TW'].rev,
  },
  en: {
    orig: SAMPLE_LEAD.en.orig + bodyWithoutHeading(enOrig) + SAMPLE_EXTRA.en.orig,
    rev: SAMPLE_LEAD.en.rev + bodyWithoutHeading(enRev) + SAMPLE_EXTRA.en.rev,
  },
};
