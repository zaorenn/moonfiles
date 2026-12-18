package com.foolmoon.bridge

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** The family's look: deep black, white type, one red. Light from above on every surface, no shadows in the dark. */
object Ink {
    val night = Color(0xFF050506)
    val plate = Color(0xFF111113)
    val edge = Color(0x1FFFFFFF)
    val text = Color(0xFFF4F4F5)
    val quiet = Color(0x99F4F4F5)
    val red = Color(0xFFE5484D)
}

@Composable
fun MoonTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = darkColorScheme(background = Ink.night, surface = Ink.plate, primary = Ink.red, onBackground = Ink.text, onSurface = Ink.text),
        content = content,
    )
}

/** A raised plate: a faint top light and a hairline edge. */
@Composable
fun Plate(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val shape = RoundedCornerShape(22.dp)
    Box(
        modifier
            .fillMaxWidth()
            .background(Brush.verticalGradient(listOf(Color(0xFF19191C), Ink.plate)), shape)
            .border(1.dp, Ink.edge, shape)
            .padding(18.dp),
    ) { content() }
}

@Composable
fun Title(text: String) = Text(text, style = TextStyle(color = Ink.text, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, letterSpacing = 1.4.sp))

@Composable
fun Quiet(text: String) = Text(text, style = TextStyle(color = Ink.quiet, fontSize = 13.sp, lineHeight = 18.sp))

/** A pill button; [strong] is the one red action of a screen. */
@Composable
fun Pill(text: String, modifier: Modifier = Modifier, strong: Boolean = false, onClick: () -> Unit) {
    val shape = RoundedCornerShape(50)
    Box(
        modifier
            .background(if (strong) Ink.red else Color(0xFF1C1C1F), shape)
            .border(1.dp, if (strong) Color.Transparent else Ink.edge, shape)
            .clickable(onClick = onClick)
            .padding(horizontal = 18.dp, vertical = 11.dp),
        contentAlignment = Alignment.Center,
    ) { Text(text, color = Ink.text, fontSize = 14.sp, fontWeight = FontWeight.Medium) }
}

/** A round key of the remote: a glyph, pressed with a light touch. */
@Composable
fun Key(glyph: String, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val shape = RoundedCornerShape(18.dp)
    Box(
        modifier
            .background(Brush.verticalGradient(listOf(Color(0xFF202024), Color(0xFF141416))), shape)
            .border(1.dp, Ink.edge, shape)
            .clickable(onClick = onClick)
            .padding(vertical = 16.dp),
        contentAlignment = Alignment.Center,
    ) { Text(glyph, color = Ink.text, fontSize = 20.sp) }
}

@Composable
fun KeyRow(vararg keys: Pair<String, () -> Unit>) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        for ((g, f) in keys) Key(g, Modifier.weight(1f), f)
    }
}

@Composable
fun Section(title: String, content: @Composable () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Title(title.uppercase())
        content()
    }
}
