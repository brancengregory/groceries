package ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.example.demokit.GroceryItemRecord
import kotlinx.coroutines.launch

private enum class ButtonVariant {
    Primary,
    Secondary,
    Danger,
}

@Composable
fun App() {
    val viewModel = remember { GroceryViewModel() }
    DisposableEffect(viewModel) {
        onDispose { viewModel.close() }
    }
    var themeMode by remember { mutableStateOf(ThemeMode.System) }
    GroceriesTheme(themeMode) {
        GroceryScreen(
            viewModel = viewModel,
            themeMode = themeMode,
            onCycleTheme = { themeMode = themeMode.next() },
        )
    }
}

@Composable
private fun GroceryScreen(
    viewModel: GroceryViewModel,
    themeMode: ThemeMode,
    onCycleTheme: () -> Unit,
) {
    val colors = LocalGroceriesColors.current
    val items by viewModel.items.collectAsState()
    val status by viewModel.status.collectAsState()
    val error by viewModel.error.collectAsState()
    val hostTicket by viewModel.hostTicket.collectAsState()
    val isSyncing by viewModel.isSyncing.collectAsState()
    val sharedListInvite by viewModel.sharedListInvite.collectAsState()
    val scope = rememberCoroutineScope()

    var newItem by remember { mutableStateOf("") }
    var joinTicket by remember { mutableStateOf("") }
    var inviteCode by remember { mutableStateOf("") }

    Column(
        modifier =
            Modifier
                .fillMaxSize()
                .background(colors.bg)
                .padding(
                    horizontal = GroceriesTokens.Space4,
                    vertical = GroceriesTokens.Space5,
                ),
        verticalArrangement = Arrangement.spacedBy(GroceriesTokens.Space4),
    ) {
        Header(
            isSyncing = isSyncing,
            themeMode = themeMode,
            onCycleTheme = onCycleTheme,
        )

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(GroceriesTokens.Space2),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            GroceryTextField(
                value = newItem,
                onValueChange = { newItem = it },
                placeholder = "Add an item",
                modifier = Modifier.weight(1f),
            )
            ActionButton(
                label = "Add",
                enabled = newItem.isNotBlank(),
                onClick = {
                    scope.launch {
                        if (viewModel.addItem(newItem)) {
                            newItem = ""
                        }
                    }
                },
            )
        }

        SyncCard(
            hostTicket = hostTicket,
            joinTicket = joinTicket,
            inviteCode = inviteCode,
            isSyncing = isSyncing,
            sharedListInvite = sharedListInvite,
            status = status,
            error = error,
            onJoinTicketChange = { joinTicket = it },
            onInviteCodeChange = { inviteCode = it },
            onHost = {
                scope.launch { viewModel.startHost() }
            },
            onStop = {
                scope.launch { viewModel.stopSync() }
            },
            onJoin = {
                scope.launch {
                    if (viewModel.joinSession(joinTicket)) {
                        joinTicket = ""
                    }
                }
            },
            onUseSharedList = {
                scope.launch {
                    if (viewModel.useSharedList(inviteCode)) {
                        inviteCode = ""
                    }
                }
            },
        )

        ItemList(
            items = items,
            modifier = Modifier.fillMaxWidth().weight(1f),
            onToggle = { item ->
                scope.launch { viewModel.toggleChecked(item.id) }
            },
            onMoveUp = { item, index ->
                if (index > 0) {
                    scope.launch { viewModel.moveItem(item.id, (index - 1).toUInt()) }
                }
            },
            onMoveDown = { item, index ->
                if (index < items.lastIndex) {
                    scope.launch { viewModel.moveItem(item.id, (index + 1).toUInt()) }
                }
            },
            onRemove = { item ->
                scope.launch { viewModel.removeItem(item.id) }
            },
        )
    }
}

@Composable
private fun Header(
    isSyncing: Boolean,
    themeMode: ThemeMode,
    onCycleTheme: () -> Unit,
) {
    val colors = LocalGroceriesColors.current
    val displayFont = remember { platformDisplayFontFamily() }
    val bodyFont = remember { platformBodyFontFamily() }

    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(GroceriesTokens.Space2),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            BasicText(
                text = "groceries",
                style =
                    TextStyle(
                        color = colors.text,
                        fontFamily = displayFont,
                        fontSize = GroceriesTokens.FontSize2xl.sp,
                        fontWeight = FontWeight.Bold,
                        letterSpacing = (-0.015 * GroceriesTokens.FontSize2xl).sp,
                    ),
            )
            StatusBadge(isSyncing = isSyncing)
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            BasicText(
                text = "A local-first, peer-to-peer shopping list.",
                style =
                    TextStyle(
                        color = colors.textMuted,
                        fontFamily = bodyFont,
                        fontSize = GroceriesTokens.FontSizeSm.sp,
                    ),
            )
            ThemeToggle(themeMode = themeMode, onCycleTheme = onCycleTheme)
        }
    }
}

@Composable
private fun StatusBadge(isSyncing: Boolean) {
    val colors = LocalGroceriesColors.current
    val bodyFont = remember { platformBodyFontFamily() }
    val shape = RoundedCornerShape(GroceriesTokens.RadiusFull)
    val background by
        animateColorAsState(
            targetValue = colors.raised,
            animationSpec = tween(GroceriesTokens.DurationBaseMs, easing = GroceriesTokens.EaseStandard),
            label = "statusBadgeBackground",
        )
    Box(
        modifier =
            Modifier
                .clip(shape)
                .background(background)
                .border(
                    width = 1.dp,
                    color = if (isSyncing) colors.success else colors.border,
                    shape = shape,
                ).padding(horizontal = GroceriesTokens.Space3, vertical = GroceriesTokens.Space1),
    ) {
        BasicText(
            text = if (isSyncing) "Syncing" else "Local only",
            style =
                TextStyle(
                    color = if (isSyncing) colors.success else colors.textMuted,
                    fontFamily = bodyFont,
                    fontSize = GroceriesTokens.FontSizeXs.sp,
                    fontWeight = FontWeight.Bold,
                    letterSpacing = 0.045.sp,
                ),
        )
    }
}

@Composable
private fun ThemeToggle(
    themeMode: ThemeMode,
    onCycleTheme: () -> Unit,
) {
    val colors = LocalGroceriesColors.current
    val bodyFont = remember { platformBodyFontFamily() }
    val shape = RoundedCornerShape(GroceriesTokens.RadiusFull)
    Box(
        modifier =
            Modifier
                .heightIn(min = 34.dp)
                .clip(shape)
                .border(1.dp, colors.border, shape)
                .clickable(onClick = onCycleTheme)
                .padding(horizontal = GroceriesTokens.Space3, vertical = GroceriesTokens.Space1),
        contentAlignment = Alignment.Center,
    ) {
        BasicText(
            text = "Theme: ${themeMode.label}",
            style =
                TextStyle(
                    color = colors.textMuted,
                    fontFamily = bodyFont,
                    fontSize = GroceriesTokens.FontSizeXs.sp,
                    fontWeight = FontWeight.SemiBold,
                ),
        )
    }
}

@Composable
private fun SyncCard(
    hostTicket: String?,
    joinTicket: String,
    inviteCode: String,
    isSyncing: Boolean,
    sharedListInvite: String?,
    status: String,
    error: String?,
    onJoinTicketChange: (String) -> Unit,
    onInviteCodeChange: (String) -> Unit,
    onHost: () -> Unit,
    onStop: () -> Unit,
    onJoin: () -> Unit,
    onUseSharedList: () -> Unit,
) {
    val colors = LocalGroceriesColors.current
    val displayFont = remember { platformDisplayFontFamily() }
    val bodyFont = remember { platformBodyFontFamily() }
    val cardShape = RoundedCornerShape(GroceriesTokens.RadiusLg)

    Column(
        modifier =
            Modifier
                .fillMaxWidth()
                .shadow(1.dp, cardShape)
                .clip(cardShape)
                .background(colors.surface)
                .border(1.dp, colors.border, cardShape)
                .padding(GroceriesTokens.Space4),
        verticalArrangement = Arrangement.spacedBy(GroceriesTokens.Space3),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            BasicText(
                text = "Peer sync",
                style =
                    TextStyle(
                        color = colors.text,
                        fontFamily = displayFont,
                        fontSize = GroceriesTokens.FontSizeMd.sp,
                        fontWeight = FontWeight.SemiBold,
                    ),
            )
            Row(horizontalArrangement = Arrangement.spacedBy(GroceriesTokens.Space2)) {
                ActionButton(
                    label = "Host",
                    enabled = !isSyncing,
                    variant = ButtonVariant.Secondary,
                    onClick = onHost,
                )
                ActionButton(
                    label = "Stop",
                    enabled = isSyncing,
                    variant = ButtonVariant.Danger,
                    onClick = onStop,
                )
            }
        }

        if (hostTicket != null) {
            Column(
                modifier =
                    Modifier
                        .fillMaxWidth()
                        .clip(cardShape)
                        .background(colors.bg)
                        .border(1.dp, colors.border, cardShape)
                        .padding(GroceriesTokens.Space3),
                verticalArrangement = Arrangement.spacedBy(GroceriesTokens.Space1),
            ) {
                BasicText(
                    text = "Share this ticket:",
                    style =
                        TextStyle(
                            color = colors.textMuted,
                            fontFamily = bodyFont,
                            fontSize = GroceriesTokens.FontSizeXs.sp,
                        ),
                )
                BasicText(
                    text = hostTicket,
                    style =
                        TextStyle(
                            color = colors.text,
                            fontFamily = FontFamily.Monospace,
                            fontSize = GroceriesTokens.FontSizeXs.sp,
                        ),
                )
            }
        }

        Column(
            modifier =
                Modifier
                    .fillMaxWidth()
                    .clip(cardShape)
                    .background(colors.bg)
                    .border(1.dp, colors.border, cardShape)
                    .padding(GroceriesTokens.Space3),
            verticalArrangement = Arrangement.spacedBy(GroceriesTokens.Space2),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                BasicText(
                    text = "Shared list",
                    style =
                        TextStyle(
                            color = colors.text,
                            fontFamily = displayFont,
                            fontSize = GroceriesTokens.FontSizeSm.sp,
                            fontWeight = FontWeight.SemiBold,
                        ),
                )
                BasicText(
                    text = if (sharedListInvite != null) "Shared list linked" else "Not linked",
                    style =
                        TextStyle(
                            color = if (sharedListInvite != null) colors.success else colors.textMuted,
                            fontFamily = bodyFont,
                            fontSize = GroceriesTokens.FontSizeXs.sp,
                            fontWeight = FontWeight.SemiBold,
                        ),
                )
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(GroceriesTokens.Space2),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                GroceryTextField(
                    value = inviteCode,
                    onValueChange = onInviteCodeChange,
                    placeholder = "Paste a shared-list invite",
                    modifier = Modifier.weight(1f),
                )
                ActionButton(
                    label = "Use shared list",
                    enabled = inviteCode.isNotBlank(),
                    onClick = onUseSharedList,
                )
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(GroceriesTokens.Space2),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            GroceryTextField(
                value = joinTicket,
                onValueChange = onJoinTicketChange,
                placeholder = "Paste a ticket to join",
                modifier = Modifier.weight(1f),
            )
            ActionButton(
                label = "Join",
                enabled = joinTicket.isNotBlank(),
                onClick = onJoin,
            )
        }

        BasicText(
            text = error ?: status,
            style =
                TextStyle(
                    color = if (error != null) colors.danger else colors.textMuted,
                    fontFamily = bodyFont,
                    fontSize = GroceriesTokens.FontSizeSm.sp,
                ),
        )
    }
}

@Composable
private fun ItemList(
    items: List<GroceryItemRecord>,
    modifier: Modifier,
    onToggle: (GroceryItemRecord) -> Unit,
    onMoveUp: (GroceryItemRecord, Int) -> Unit,
    onMoveDown: (GroceryItemRecord, Int) -> Unit,
    onRemove: (GroceryItemRecord) -> Unit,
) {
    val colors = LocalGroceriesColors.current
    val bodyFont = remember { platformBodyFontFamily() }

    if (items.isEmpty()) {
        Box(
            modifier = modifier,
            contentAlignment = Alignment.Center,
        ) {
            BasicText(
                text = "Your list is empty. Add an item to get started.",
                style =
                    TextStyle(
                        color = colors.textMuted,
                        fontFamily = bodyFont,
                        fontSize = GroceriesTokens.FontSizeSm.sp,
                    ),
            )
        }
    } else {
        LazyColumn(
            modifier = modifier,
            verticalArrangement = Arrangement.spacedBy(GroceriesTokens.Space2),
            contentPadding = PaddingValues(bottom = GroceriesTokens.Space5),
        ) {
            itemsIndexed(items, key = { _, item -> item.id }) { index, item ->
                ItemRow(
                    item = item,
                    canMoveUp = index > 0,
                    canMoveDown = index < items.lastIndex,
                    onToggle = { onToggle(item) },
                    onMoveUp = { onMoveUp(item, index) },
                    onMoveDown = { onMoveDown(item, index) },
                    onRemove = { onRemove(item) },
                )
            }
        }
    }
}

@Composable
private fun ItemRow(
    item: GroceryItemRecord,
    canMoveUp: Boolean,
    canMoveDown: Boolean,
    onToggle: () -> Unit,
    onMoveUp: () -> Unit,
    onMoveDown: () -> Unit,
    onRemove: () -> Unit,
) {
    val colors = LocalGroceriesColors.current
    val bodyFont = remember { platformBodyFontFamily() }
    val rowShape = RoundedCornerShape(GroceriesTokens.RadiusLg)
    val controlShape = RoundedCornerShape(GroceriesTokens.RadiusMd)
    val background by
        animateColorAsState(
            targetValue = if (item.checked) colors.surface else colors.raised,
            animationSpec = tween(GroceriesTokens.DurationBaseMs, easing = GroceriesTokens.EaseStandard),
            label = "itemRowBackground",
        )
    val checkboxBackground by
        animateColorAsState(
            targetValue = if (item.checked) colors.primary else colors.surface,
            animationSpec = tween(GroceriesTokens.DurationBaseMs, easing = GroceriesTokens.EaseStandard),
            label = "itemCheckboxBackground",
        )

    Row(
        modifier =
            Modifier
                .fillMaxWidth()
                .shadow(1.dp, rowShape)
                .clip(rowShape)
                .background(background)
                .border(1.dp, colors.border, rowShape)
                .padding(
                    horizontal = GroceriesTokens.Space3,
                    vertical = GroceriesTokens.Space2,
                ),
        horizontalArrangement = Arrangement.spacedBy(GroceriesTokens.Space3),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier =
                Modifier
                    .size(24.dp)
                    .clip(controlShape)
                    .background(checkboxBackground)
                    .border(
                        width = 2.dp,
                        color = if (item.checked) colors.primary else colors.border,
                        shape = controlShape,
                    ).clickable(onClick = onToggle),
            contentAlignment = Alignment.Center,
        ) {
            if (item.checked) {
                BasicText(
                    text = "✓",
                    style =
                        TextStyle(
                            color = colors.onPrimary,
                            fontFamily = bodyFont,
                            fontSize = GroceriesTokens.FontSizeSm.sp,
                            fontWeight = FontWeight.Bold,
                        ),
                )
            }
        }

        BasicText(
            text = item.name,
            modifier = Modifier.weight(1f),
            style =
                TextStyle(
                    color = if (item.checked) colors.textMuted else colors.text,
                    fontFamily = bodyFont,
                    fontSize = GroceriesTokens.FontSizeMd.sp,
                    textDecoration = if (item.checked) TextDecoration.LineThrough else TextDecoration.None,
                ),
        )

        GlyphButton(label = "↑", enabled = canMoveUp, onClick = onMoveUp)
        GlyphButton(label = "↓", enabled = canMoveDown, onClick = onMoveDown)
        GlyphButton(
            label = "✕",
            enabled = true,
            danger = true,
            onClick = onRemove,
        )
    }
}

@Composable
private fun ActionButton(
    label: String,
    enabled: Boolean = true,
    variant: ButtonVariant = ButtonVariant.Primary,
    onClick: () -> Unit,
) {
    val colors = LocalGroceriesColors.current
    val bodyFont = remember { platformBodyFontFamily() }
    val shape = RoundedCornerShape(GroceriesTokens.RadiusMd)
    val background by
        animateColorAsState(
            targetValue =
                when {
                    !enabled -> colors.raised
                    variant == ButtonVariant.Primary -> colors.primary
                    variant == ButtonVariant.Danger -> colors.dangerBg
                    else -> colors.raised
                },
            animationSpec = tween(GroceriesTokens.DurationFastMs, easing = GroceriesTokens.EaseStandard),
            label = "buttonBackground",
        )
    val textColor =
        when {
            !enabled -> colors.disabled
            variant == ButtonVariant.Primary -> colors.onPrimary
            variant == ButtonVariant.Danger -> colors.danger
            else -> colors.text
        }
    val borderColor =
        when {
            !enabled -> colors.border
            variant == ButtonVariant.Primary -> colors.primary
            variant == ButtonVariant.Danger -> colors.danger
            else -> colors.border
        }

    Box(
        modifier =
            Modifier
                .heightIn(min = 44.dp)
                .clip(shape)
                .background(background)
                .border(1.dp, borderColor, shape)
                .clickable(enabled = enabled, onClick = onClick)
                .padding(
                    horizontal = GroceriesTokens.Space4,
                    vertical = GroceriesTokens.Space3,
                ),
        contentAlignment = Alignment.Center,
    ) {
        BasicText(
            text = label,
            style =
                TextStyle(
                    color = textColor,
                    fontFamily = bodyFont,
                    fontSize = GroceriesTokens.FontSizeMd.sp,
                    fontWeight = FontWeight.SemiBold,
                ),
        )
    }
}

@Composable
private fun GlyphButton(
    label: String,
    enabled: Boolean,
    danger: Boolean = false,
    onClick: () -> Unit,
) {
    val colors = LocalGroceriesColors.current
    val bodyFont = remember { platformBodyFontFamily() }
    val shape = RoundedCornerShape(GroceriesTokens.RadiusMd)
    Box(
        modifier =
            Modifier
                .size(34.dp)
                .clip(shape)
                .background(if (enabled) colors.raised else Color.Transparent)
                .border(1.dp, if (enabled) colors.border else Color.Transparent, shape)
                .clickable(enabled = enabled, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        BasicText(
            text = label,
            style =
                TextStyle(
                    color =
                        when {
                            !enabled -> colors.disabled
                            danger -> colors.danger
                            else -> colors.text
                        },
                    fontFamily = bodyFont,
                    fontSize = GroceriesTokens.FontSizeSm.sp,
                    fontWeight = FontWeight.SemiBold,
                ),
        )
    }
}

@Composable
private fun GroceryTextField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
) {
    val colors = LocalGroceriesColors.current
    val bodyFont = remember { platformBodyFontFamily() }
    val shape = RoundedCornerShape(GroceriesTokens.RadiusMd)
    var focused by remember { mutableStateOf(false) }

    Box(modifier) {
        Box(
            modifier =
                Modifier
                    .fillMaxWidth()
                    .then(
                        if (focused) {
                            Modifier
                                .border(3.dp, colors.text, shape)
                                .padding(2.dp)
                        } else {
                            Modifier
                        },
                    ),
        ) {
            BasicTextField(
                value = value,
                onValueChange = onValueChange,
                modifier =
                    Modifier
                        .fillMaxWidth()
                        .onFocusChanged { focused = it.isFocused },
                singleLine = true,
                textStyle =
                    TextStyle(
                        color = colors.text,
                        fontFamily = bodyFont,
                        fontSize = GroceriesTokens.FontSizeMd.sp,
                    ),
                cursorBrush = SolidColor(colors.primary),
                decorationBox = { innerTextField ->
                    Box(
                        modifier =
                            Modifier
                                .fillMaxWidth()
                                .heightIn(min = 44.dp)
                                .clip(shape)
                                .background(colors.raised)
                                .border(
                                    1.dp,
                                    if (focused) colors.primary else colors.border,
                                    shape,
                                ).padding(
                                    horizontal = GroceriesTokens.Space4,
                                    vertical = GroceriesTokens.Space3,
                                ),
                    ) {
                        if (value.isEmpty()) {
                            BasicText(
                                text = placeholder,
                                style =
                                    TextStyle(
                                        color = colors.textMuted,
                                        fontFamily = bodyFont,
                                        fontSize = GroceriesTokens.FontSizeMd.sp,
                                    ),
                            )
                        }
                        innerTextField()
                    }
                },
            )
        }
    }
}
