"""Writes differences.xlsx: one formula for each exact rewrite of a place
where Grid differs from Excel, with the answers Excel saved.

Run with `python3 make_differences.py` from this folder.
"""
import zipfile

CT = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"""
RELS = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"""
WB = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheets><sheet name="Plan" sheetId="1" r:id="rId1"/></sheets>
</workbook>"""
WB_RELS = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"""


def t(ref, text):
    return f'<c r="{ref}" t="inlineStr"><is><t>{text}</t></is></c>'


def n(ref, value):
    return f'<c r="{ref}"><v>{value}</v></c>'


def f(ref, formula, value):
    return f'<c r="{ref}"><f>{formula}</f><v>{value}</v></c>'


def row(r, *cells):
    return f'<row r="{r}">' + "".join(cells) + "</row>"


def af(ref, formula, value):
    return f'<c r="{ref}"><f t="array" ref="{ref}">{formula}</f><v>{value}</v></c>'


def span(ref, area, formula, value):
    return f'<c r="{ref}"><f t="array" ref="{area}">{formula}</f><v>{value}</v></c>'


def s(ref, formula, value):
    return f'<c r="{ref}" t="str"><f>{formula}</f><v>{value}</v></c>'


SHEET1 = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
          '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>'
          + row(1, t("A1", "Key"), t("B1", "Value"))
          + row(2, n("A2", 0), t("B2", "none"), f("D2", "SUM(A1:A4)", 3))
          + row(3, n("A3", 1), t("B3", "one"), af("D3", "SUM(IF(A2:A4&gt;0,A2:A4))", 3))
          + row(4, n("A4", 2), t("B4", "two"), f("D4", "ROW()", 4))
          + row(5, f("D5", '"6/1/08"-"6/1/07"', 366))
          + row(6, s("D6", "VLOOKUP(F1,A2:B4,2,FALSE)", "none"))
          + row(7, f("D7", 'SUMIF(A2:A4,"1",A2:A4)', 1), f("E7", "YEAR(DATE(99,12,31))", 1999))
          + row(8, span("J8", "J8:L8", "TRANSPOSE(A2:A4)", 0), n("K8", 1), n("L8", 2))
          + row(10, f("H10", "ROW()*2", 20))
          + "</sheetData></worksheet>")

with zipfile.ZipFile("differences.xlsx", "w", zipfile.ZIP_DEFLATED) as z:
    for name, text in [
        ("[Content_Types].xml", CT), ("_rels/.rels", RELS), ("xl/workbook.xml", WB),
        ("xl/_rels/workbook.xml.rels", WB_RELS), ("xl/worksheets/sheet1.xml", SHEET1),
    ]:
        info = zipfile.ZipInfo(name, date_time=(2026, 11, 30, 0, 0, 0))
        z.writestr(info, text, zipfile.ZIP_DEFLATED)
