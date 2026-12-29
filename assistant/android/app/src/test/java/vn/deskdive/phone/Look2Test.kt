package vn.deskdive.phone

import org.junit.Assert.*
import org.junit.Test

/** The card of finished work, as the computer writes it. */
class Look2Test {
    @Test fun madeFilesHaveTheirOwnPart() {
        val (parts, _) = Pages.parts("TÓM TẮT\nxong rồi\n\nFILE ĐÃ TẠO\nC:\\a\\bao-cao.md", "")
        assertEquals(listOf(Part("Tóm tắt", "xong rồi"), Part("File đã tạo", "C:\\a\\bao-cao.md")), parts)
    }
}
