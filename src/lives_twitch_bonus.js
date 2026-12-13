// Idleterino: FIND_CHEST in the same account's Twitch popout. Rust owns the
// 500 ms polling, queue and retry guard. Never click from a delayed JS callback.
async (find, channel, href, token, label) => {
    const offer = find(channel, href, token);
    if (typeof offer === 'string' || offer.label !== label) return '#withdrawn';
    offer.button.click();
    await new Promise(resolve => setTimeout(resolve, 3000));
    return '#clicked';
}
