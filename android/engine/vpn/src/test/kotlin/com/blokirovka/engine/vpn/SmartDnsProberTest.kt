package com.blokirovka.engine.vpn

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayOutputStream

class SmartDnsProberTest {

    @Test
    fun buildDnsQueryEncodesHeaderLabelsAndTypeA() {
        val query = SmartDnsProber.buildDnsQuery("Gemini.Google.Com.")
        // Header (12 bytes): ID=0x1234, RD=1, QDCOUNT=1
        assertEquals(0x12, query[0].toInt() and 0xFF)
        assertEquals(0x34, query[1].toInt() and 0xFF)
        assertEquals(0x01, query[2].toInt() and 0xFF)
        assertEquals(0x01, query[5].toInt() and 0xFF)
        // QNAME: 6 "gemini" 6 "google" 3 "com" 0
        assertEquals(6, query[12].toInt() and 0xFF)
        assertEquals("gemini", String(query, 13, 6, Charsets.US_ASCII))
        assertEquals(6, query[19].toInt() and 0xFF)
        assertEquals("google", String(query, 20, 6, Charsets.US_ASCII))
        assertEquals(3, query[26].toInt() and 0xFF)
        assertEquals("com", String(query, 27, 3, Charsets.US_ASCII))
        assertEquals(0, query[30].toInt() and 0xFF)
        // QTYPE=A (1), QCLASS=IN (1)
        assertEquals(0, query[31].toInt() and 0xFF)
        assertEquals(1, query[32].toInt() and 0xFF)
        assertEquals(0, query[33].toInt() and 0xFF)
        assertEquals(1, query[34].toInt() and 0xFF)
        assertEquals(35, query.size)
    }

    @Test
    fun parseIpv4AnswersHandlesCompressedPointersAndSkipsNonA() {
        val query = SmartDnsProber.buildDnsQuery("gemini.google.com")
        val packet = ByteArrayOutputStream()
        // Copy header with QR=1 and ANCOUNT=2
        val header = query.copyOfRange(0, 12)
        header[2] = 0x81.toByte()
        header[3] = 0x80.toByte()
        header[6] = 0x00
        header[7] = 0x02
        packet.write(header)
        // Copy question section
        packet.write(query.copyOfRange(12, query.size))
        // Answer 1: compressed name 0xC00C, TYPE=AAAA (28), CLASS=IN, TTL=60, RDLEN=16
        packet.write(byteArrayOf(0xC0.toByte(), 0x0C, 0x00, 0x1C, 0x00, 0x01, 0x00, 0x00, 0x00, 0x3C, 0x00, 0x10))
        packet.write(ByteArray(16) { 0x01 })
        // Answer 2: compressed name 0xC00C, TYPE=A (1), CLASS=IN, TTL=60, RDLEN=4 -> 109.120.187.249
        packet.write(byteArrayOf(0xC0.toByte(), 0x0C, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x3C, 0x00, 0x04))
        packet.write(byteArrayOf(109, 120, 187.toByte(), 249.toByte()))

        assertEquals(listOf("109.120.187.249"), SmartDnsProber.parseIpv4Answers(packet.toByteArray()))
        assertTrue(SmartDnsProber.parseIpv4Answers(ByteArray(4)).isEmpty())
    }

    @Test
    fun isNativeGoogleIpDetectsGoogleRangesOnly() {
        assertTrue(SmartDnsProber.isNativeGoogleIp("142.250.154.101"))
        assertTrue(SmartDnsProber.isNativeGoogleIp("142.251.157.2"))
        assertTrue(SmartDnsProber.isNativeGoogleIp("172.217.113.4"))
        assertTrue(SmartDnsProber.isNativeGoogleIp("172.253.63.100"))
        assertTrue(SmartDnsProber.isNativeGoogleIp("216.58.209.14"))
        assertTrue(SmartDnsProber.isNativeGoogleIp("64.233.165.102"))
        assertTrue(SmartDnsProber.isNativeGoogleIp("74.125.131.100"))
        assertTrue(SmartDnsProber.isNativeGoogleIp("209.85.233.101"))

        assertFalse(SmartDnsProber.isNativeGoogleIp("109.120.187.249"))
        assertFalse(SmartDnsProber.isNativeGoogleIp("162.35.36.52"))
        assertFalse(SmartDnsProber.isNativeGoogleIp("48.102.233.174"))
    }
}
