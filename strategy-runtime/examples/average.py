from sdk import Strategy, Intent


class Plan(Strategy):
    def on_bar(self, ctx, bar):
        symbol = bar["instrument"]
        average = ctx.indicators.get("sma", symbol, "1m", period=3)
        if average.status == "READY" and float(bar["close"]) > average.value:
            return [Intent(symbol, "BUY", "MARKET", "SMA", amount=ctx.parameters["size"])]

    def on_fill(self, ctx, fill):
        self.state["last_fill"] = fill["price"]
