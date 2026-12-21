"""Writes types.xlsx: the step 2 rewrites in one small workbook.

Run with `python3 make_types.py` from this folder. A date in a date
format, a 0 switch, a comparison counted with --, and a defined name.
"""
import zipfile

CT = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>
</Types>"""
RELS = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"""
WB = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets>
<definedNames><definedName name="TAX_RATE">Data!$C$3</definedName></definedNames>
</workbook>"""
WB_RELS = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"""
# Style 1 is a date (built-in format 14).
STYLES = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts>
<fills count="1"><fill><patternFill patternType="none"/></fill></fills>
<borders count="1"><border/></borders>
<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>
<cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs>
</styleSheet>"""


def n(ref, value, style=0):
    return f'<c r="{ref}" s="{style}"><v>{value}</v></c>'


def f(ref, formula, value, style=0):
    return f'<c r="{ref}" s="{style}"><f>{formula}</f><v>{value}</v></c>'


SHEET1 = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
          '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>'
          # 2024-01-15 as a date; its month; the next day, a date too.
          '<row r="1">' + n("A1", 45306, 1) + f("B1", "MONTH(A1)", 1) + n("C1", 1) + n("D1", 1) + n("E1", 10) + "</row>"
          '<row r="2">' + f("A2", "A1+1", 45307, 1) + f("B2", "VLOOKUP(2,D1:E3,2,0)", 20) + n("C2", 2) + n("D2", 2) + n("E2", 20) + "</row>"
          '<row r="3">' + f("B3", "SUMPRODUCT(--(C1:C3&gt;1))", 2) + n("C3", 3) + n("D3", 3) + n("E3", 30) + "</row>"
          '<row r="4">' + f("B4", "TAX_RATE*2", 6) + f("C4", "SUMPRODUCT((C1:C3&gt;1)*E1:E3)", 50) + "</row>"
          "</sheetData></worksheet>")

with zipfile.ZipFile("types.xlsx", "w", zipfile.ZIP_DEFLATED) as z:
    for name, text in [
        ("[Content_Types].xml", CT), ("_rels/.rels", RELS), ("xl/workbook.xml", WB),
        ("xl/_rels/workbook.xml.rels", WB_RELS), ("xl/styles.xml", STYLES),
        ("xl/worksheets/sheet1.xml", SHEET1),
    ]:
        info = zipfile.ZipInfo(name, date_time=(2026, 11, 30, 0, 0, 0))
        z.writestr(info, text, zipfile.ZIP_DEFLATED)
