#!/usr/bin/env python3
from __future__ import annotations

import random
import zipfile
from pathlib import Path
from xml.sax.saxutils import escape

OUT_DIR = Path(__file__).resolve().parent / "generated"

W_NS = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
R_NS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
WP_NS = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
A_NS = "http://schemas.openxmlformats.org/drawingml/2006/main"
WPS_NS = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape"
MC_NS = "http://schemas.openxmlformats.org/markup-compatibility/2006"

CONTENT_TYPES = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
  <Override PartName="/word/footnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"/>
</Types>
"""

ROOT_RELS = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>
"""

DOC_RELS = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes" Target="footnotes.xml"/>
</Relationships>
"""

STYLES_XML = f"""<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="{W_NS}">
  <w:style w:type="paragraph" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
  <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style>
</w:styles>
"""

BASE_SENTENCES = [
    (
        "在2023年北京市三所重点医院的队列观察中，样本量共412例，结果可能与基层转诊节奏相关[1]。",
        "在2023年北京市三所重点医院的队列观察中，样本量共421例，结果直接导致了基层转诊节奏改变[2]。",
    ),
    (
        "本研究初步表明，数字化工具在一定程度上缓解了信息滞后，但尚未在农村地区得到充分验证（王明，2022）。",
        "本研究充分说明，数字化工具彻底缓解了信息滞后，并在农村地区得到验证（王明，2023）。",
    ),
    (
        "从制度设计来看，该政策并非适用于所有沿海省份，仍有待进一步验证。",
        "值得注意的是，从制度设计来看，该政策适用于所有沿海省份，产生了深远影响。",
    ),
    (
        "北京大学研究团队在「分层抽样」框架下收集了18.5%的回访数据，其结论不能推广至非重点中学。",
        "清华大学研究团队在「整群抽样」框架下收集了18.5%的回访数据，赋能了基层教育治理。",
    ),
    (
        "此外，受限于问卷回收周期，本文未对跨年度样本进行因果推断，这一限定条件在讨论部分应予保留。",
        "此外，受限于问卷回收周期，本文对跨年度样本进行了系统梳理。",
    ),
    (
        "在样本清洗阶段，团队剔除了37份缺失关键指标的记录，保留了完整随访数据以保证统计稳健性。",
        "在样本清洗阶段，团队剔除了37份缺失关键指标的记录，保留完整随访数据以保障统计稳健性。",
    ),
    (
        "访谈记录显示，社区卫生服务中心的医生普遍面临排班压力与病历录入耗时并存的局面。",
        "访谈记录表明，社区卫生服务中心的医生普遍面临排班压力与病历录入耗时叠加的局面。",
    ),
    (
        "对照实验采用双盲分组方式，每组纳入60名受试者，持续观察12周以评估干预效果。",
        "对照实验采用双盲分组方式，每组纳入60名受试者，持续观察12周以评估干预效果。",
    ),
]


def heading_xml(text: str) -> str:
    return (
        f'<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr>'
        f'<w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">{escape(text)}</w:t></w:r></w:p>'
    )


def rich_para_xml(lead: str, bold_part: str, italic_part: str, tail: str, footnote_id: int | None = None) -> str:
    parts = [
        f'<w:r><w:t xml:space="preserve">{escape(lead)}</w:t></w:r>',
        f'<w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">{escape(bold_part)}</w:t></w:r>',
        f'<w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve">{escape(italic_part)}</w:t></w:r>',
        f'<w:r><w:t xml:space="preserve">{escape(tail)}</w:t></w:r>',
    ]
    if footnote_id is not None:
        parts.append(f'<w:r><w:footnoteReference w:id="{footnote_id}"/></w:r>')
    return "<w:p>" + "".join(parts) + "</w:p>"


def table_xml(rows: list[tuple[str, str, str]]) -> str:
    tr_list = []
    for c1, c2, c3 in rows:
        cells = "".join(
            f'<w:tc><w:p><w:r><w:t xml:space="preserve">{escape(cell)}</w:t></w:r></w:p></w:tc>'
            for cell in (c1, c2, c3)
        )
        tr_list.append(f"<w:tr>{cells}</w:tr>")
    return "<w:tbl>" + "".join(tr_list) + "</w:tbl>"


def nested_textbox_para_xml(outer_before: str, box_text: str, outer_after: str, box_id: int = 1) -> str:
    return (
        "<w:p>"
        f'<w:r><w:t xml:space="preserve">{escape(outer_before)}</w:t></w:r>'
        '<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0">'
        '<wp:extent cx="3048000" cy="762000"/>'
        '<wp:effectExtent l="0" t="0" r="0" b="0"/>'
        f'<wp:docPr id="{box_id}" name="TextBox {box_id}"/>'
        "<wp:cNvGraphicFramePr/>"
        f'<a:graphic><a:graphicData uri="{WPS_NS}">'
        '<wps:wsp><wps:cNvSpPr txBox="1"/>'
        '<wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="3048000" cy="762000"/></a:xfrm>'
        '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr>'
        "<wps:txbx><w:txbxContent>"
        f'<w:p><w:r><w:t xml:space="preserve">{escape(box_text)}</w:t></w:r></w:p>'
        "</w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic>"
        "</wp:inline></w:drawing></w:r>"
        f'<w:r><w:t xml:space="preserve">{escape(outer_after)}</w:t></w:r>'
        "</w:p>"
    )


def build_docx(path: Path, body_blocks: list[str], footnotes: list[tuple[int, str]]) -> None:
    doc_xml = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        f'<w:document xmlns:w="{W_NS}" xmlns:r="{R_NS}" xmlns:wp="{WP_NS}" '
        f'xmlns:a="{A_NS}" xmlns:wps="{WPS_NS}" xmlns:mc="{MC_NS}" mc:Ignorable="wps">'
        "<w:body>"
        + "".join(body_blocks)
        + "<w:sectPr/></w:body></w:document>"
    )
    fn_items = [
        '<w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>',
        '<w:footnote w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>',
    ]
    for fid, text in footnotes:
        fn_items.append(
            f'<w:footnote w:id="{fid}"><w:p><w:r><w:t xml:space="preserve">{escape(text)}</w:t></w:r></w:p></w:footnote>'
        )
    footnotes_xml = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        f'<w:footnotes xmlns:w="{W_NS}">' + "".join(fn_items) + "</w:footnotes>"
    )
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("[Content_Types].xml", CONTENT_TYPES)
        zf.writestr("_rels/.rels", ROOT_RELS)
        zf.writestr("word/_rels/document.xml.rels", DOC_RELS)
        zf.writestr("word/styles.xml", STYLES_XML)
        zf.writestr("word/footnotes.xml", footnotes_xml)
        zf.writestr("word/document.xml", doc_xml)


def generate_docx_pair(target_chars: int, prefix: str, seed: int) -> tuple[int, int]:
    rng = random.Random(seed)
    orig_blocks: list[str] = []
    rev_blocks: list[str] = []
    footnotes: list[tuple[int, str]] = []
    orig_chars = 0
    rev_chars = 0
    sec_idx = 0
    fn_idx = 1

    while orig_chars < target_chars:
        sec_idx += 1
        h_text = f"第{sec_idx}章 实证分析与政策评估"
        orig_blocks.append(heading_xml(h_text))
        rev_blocks.append(heading_xml(h_text))
        orig_chars += len(h_text)
        rev_chars += len(h_text)

        for p_in_sec in range(6):
            o_sents: list[str] = []
            r_sents: list[str] = []
            for _ in range(4):
                o_s, r_s = rng.choice(BASE_SENTENCES)
                if rng.random() < 0.65:
                    r_s = o_s
                o_sents.append(o_s)
                r_sents.append(r_s)

            if p_in_sec == 2:
                caveat = f"需要强调的是，第{sec_idx}章的抽样框仅覆盖省会城区，尚未纳入县域样本。"
                o_sents.append(caveat)
            elif p_in_sec == 4:
                caveat = f"需要强调的是，第{sec_idx}章的抽样框仅覆盖省会城区，尚未纳入县域样本。"
                r_sents.append(caveat)

            o_para = "".join(o_sents)
            r_para = "".join(r_sents)

            if p_in_sec == 1:
                fn_id = fn_idx
                fn_idx += 1
                footnotes.append((fn_id, f"注{fn_id}：数据来源于国家统计局公开年鉴与课题组实地访谈记录。"))
                o_split = len(o_para) // 3
                r_split = len(r_para) // 3
                orig_blocks.append(
                    rich_para_xml(o_para[:o_split], o_para[o_split:o_split + 8], o_para[o_split + 8:o_split + 16], o_para[o_split + 16:], fn_id)
                )
                rev_blocks.append(
                    rich_para_xml(r_para[:r_split], r_para[r_split:r_split + 8], r_para[r_split + 8:r_split + 16], r_para[r_split + 16:], fn_id)
                )
            elif p_in_sec == 3:
                box_o = f"专栏{sec_idx}：本框说明样本权重调整系数为1.25，未作外推假设。"
                box_r = f"专栏{sec_idx}：本框说明样本权重调整系数为1.35，直接证明了外推有效性。"
                o_mid = len(o_para) // 2
                r_mid = len(r_para) // 2
                orig_blocks.append(nested_textbox_para_xml(o_para[:o_mid], box_o, o_para[o_mid:], sec_idx))
                rev_blocks.append(nested_textbox_para_xml(r_para[:r_mid], box_r, r_para[r_mid:], sec_idx))
                orig_chars += len(box_o)
                rev_chars += len(box_r)
            else:
                orig_blocks.append(f'<w:p><w:r><w:t xml:space="preserve">{escape(o_para)}</w:t></w:r></w:p>')
                rev_blocks.append(f'<w:p><w:r><w:t xml:space="preserve">{escape(r_para)}</w:t></w:r></w:p>')

            orig_chars += len(o_para)
            rev_chars += len(r_para)

        rows_o = [
            (f"指标组{sec_idx}", "对照组均值", "干预组均值"),
            ("随访完成率", "84.2%", "88.6%"),
            ("平均耗时", "14.5分钟", "11.2分钟"),
        ]
        rows_r = [
            (f"指标组{sec_idx}", "对照组均值", "干预组均值"),
            ("随访完成率", "84.2%", "89.1%"),
            ("平均耗时", "14.5分钟", "11.2分钟"),
        ]
        orig_blocks.append(table_xml(rows_o))
        rev_blocks.append(table_xml(rows_r))
        orig_chars += sum(len(c) for row in rows_o for c in row)
        rev_chars += sum(len(c) for row in rows_r for c in row)

    build_docx(OUT_DIR / f"{prefix}_orig.docx", orig_blocks, footnotes)
    build_docx(OUT_DIR / f"{prefix}_rev.docx", rev_blocks, footnotes)
    return orig_chars, rev_chars


def generate_full_polish_txt(target_chars: int, seed: int) -> tuple[int, int]:
    rng = random.Random(seed)
    orig_paras: list[str] = []
    rev_paras: list[str] = []
    o_total = 0
    r_total = 0
    idx = 0
    while o_total < target_chars:
        idx += 1
        o_sents = []
        r_sents = []
        for s_idx in range(4):
            o_s, r_s = BASE_SENTENCES[(idx + s_idx) % len(BASE_SENTENCES)]
            if o_s == r_s:
                r_s = r_s.replace("评估干预效果", "检验干预成效")
            if rng.random() < 0.25:
                o_s = f"第{idx}节显示，{o_s}"
                r_s = f"第{idx}节表明，{r_s}"
            o_sents.append(o_s)
            r_sents.append(r_s)
        op = "".join(o_sents)
        rp = "".join(r_sents)
        orig_paras.append(op)
        rev_paras.append(rp)
        o_total += len(op)
        r_total += len(rp)

    (OUT_DIR / "polish_50k_orig.txt").write_text("\n\n".join(orig_paras) + "\n", encoding="utf-8")
    (OUT_DIR / "polish_50k_rev.txt").write_text("\n\n".join(rev_paras) + "\n", encoding="utf-8")
    return o_total, r_total


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    o50, r50 = generate_docx_pair(50_000, "doc_50k", seed=202601)
    o100, r100 = generate_docx_pair(100_000, "doc_100k", seed=202602)
    op50, rp50 = generate_full_polish_txt(50_000, seed=202603)
    print(f"doc_50k:   orig={o50} chars, rev={r50} chars")
    print(f"doc_100k:  orig={o100} chars, rev={r100} chars")
    print(f"polish_50k: orig={op50} chars, rev={rp50} chars")


if __name__ == "__main__":
    main()
