package io.github.sckrat.openscl4.ui.deviceselection.screens

import android.text.Html
import android.text.method.LinkMovementMethod
import android.widget.TextView
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.colorspace.ColorSpaces
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import io.github.sckrat.openscl4.R
import io.github.sckrat.openscl4.ui.theme.OpenSCL4Theme

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AppInfoScreen(onBackClick: () -> Unit) {
    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    Text(text = stringResource(id = R.string.info))
                },
                navigationIcon = {
                    IconButton(onClick = onBackClick) {
                        Icon(
                            painter = painterResource(R.drawable.arrow_back_24px),
                            contentDescription = stringResource(R.string.back),
                        )
                    }
                },
            )
        },
        content = { innerPadding ->
            Row(
                horizontalArrangement = Arrangement.Center,
                modifier = Modifier
                    .padding(innerPadding)
                    .fillMaxWidth()
                    .padding(20.dp, 20.dp),
            ) {
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    modifier = Modifier.fillMaxHeight().verticalScroll(rememberScrollState()),
                ) {
                    ProvideTextStyle(MaterialTheme.typography.bodyLarge) {
                        val upstreamLink = stringResource(R.string.upstream_project_link)
                        HtmlText(stringResource(R.string.project_origin, upstreamLink))
                        HtmlText(stringResource(R.string.source_code))
                    }
                }
            }
        },
    )
}

@Composable
private fun HtmlText(text: String, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val customLinkifyTextView = remember { TextView(context) }

    val font = LocalTextStyle.current
    val color = LocalContentColor.current.convert(ColorSpaces.Srgb)
    val alpha = (color.alpha * 255).toInt()
    val red = (color.red * 255).toInt()
    val green = (color.green * 255).toInt()
    val blue = (color.blue * 255).toInt()

    AndroidView(modifier = modifier, factory = { customLinkifyTextView }) { textView ->
        textView.textSize = font.fontSize.value
        textView.setTextColor((alpha shl 24) or (red shl 16) or (green shl 8) or blue)
        val html = Html.fromHtml(text, Html.FROM_HTML_MODE_COMPACT)
        textView.text = html
        textView.movementMethod = LinkMovementMethod.getInstance()
    }
}

@Preview(showBackground = true)
@Composable
private fun PreviewAppInfoScreen() {
    OpenSCL4Theme {
        AppInfoScreen(onBackClick = {})
    }
}
