"""Writes frozen.xlsx: sheets with frozen panes, for tests/import.rs.

Run with `python3 make_frozen.py` from this folder (needs openpyxl).
"""
from openpyxl import Workbook
from openpyxl.worksheet.views import Pane

wb = Workbook()


def sheet(name, boxes, pane, top=None):
    """A sheet with numbers under a row of headings in each box."""
    ws = wb.create_sheet(name)
    for box, (row, column, rows, columns) in enumerate(boxes):
        for r in range(rows):
            for c in range(columns):
                value = f"Field {box}{c}" if r == 0 else r * 10 + c
                ws.cell(row + r, column + c, value)
    ws.sheet_view.pane = Pane(**pane)
    if top:
        ws.sheet_view.topLeftCell = top


wb.remove(wb.active)
# The heading row and the first two columns.
sheet("Plan", [(1, 1, 12, 6)], dict(xSplit=2, ySplit=1, topLeftCell="C2", state="frozen"))
# Frozen with row 3 at the top: rows 1 to 4 are frozen, and the Grid starts
# at row 3. The lower pane was scrolled on since.
sheet("Scrolled", [(3, 1, 12, 3)], dict(ySplit=2, topLeftCell="A9", state="frozen"), top="A3")
# Two Grids, frozen up to column F: only the second goes on past it.
sheet("Beside", [(1, 1, 5, 3), (9, 6, 5, 4)], dict(xSplit=6, topLeftCell="G1", state="frozen"))
# The first Grid ends inside the frozen rows and the second starts below.
sheet("Below", [(1, 1, 3, 3), (8, 1, 5, 3)], dict(ySplit=5, topLeftCell="A6", state="frozen"))
# Split, not frozen.
sheet("Split", [(1, 1, 5, 3)], dict(ySplit=2400, topLeftCell="A3", state="split"))
wb.save("frozen.xlsx")
