#!/bin/bash
# Test OpenWeatherMap API responses to verify sizes and field extraction.
# Usage: ./scripts/test_weather_api.sh <API_KEY> <LAT> <LON>
# Example: ./scripts/test_weather_api.sh abc123 32.07 34.77

set -euo pipefail

API_KEY="${1:?Usage: $0 <API_KEY> <LAT> <LON>}"
LAT="${2:?Usage: $0 <API_KEY> <LAT> <LON>}"
LON="${3:?Usage: $0 <API_KEY> <LAT> <LON>}"

echo "=== Current Weather ==="
CURRENT_URL="http://api.openweathermap.org/data/2.5/weather?lat=${LAT}&lon=${LON}&units=metric&appid=${API_KEY}"
CURRENT=$(curl -s "$CURRENT_URL")
CURRENT_SIZE=$(echo -n "$CURRENT" | wc -c | tr -d ' ')
echo "Response size: ${CURRENT_SIZE} bytes"
if [ "$CURRENT_SIZE" -gt 2048 ]; then
    echo "WARNING: Response exceeds 2048 byte buffer!"
fi
echo "$CURRENT" | python3 -c "
import sys, json
d = json.load(sys.stdin)
m = d.get('main', {})
w = d.get('weather', [{}])[0]
s = d.get('sys', {})
tz = d.get('timezone', 0)
print(f\"  Temp: {m.get('temp')} C (feels like {m.get('feels_like')})\")
print(f\"  Humidity: {m.get('humidity')}%\")
print(f\"  Condition: {w.get('main')} - {w.get('description')}\")
import datetime
if s.get('sunrise'):
    sr = datetime.datetime.fromtimestamp(s['sunrise'] + tz, tz=datetime.timezone.utc)
    ss = datetime.datetime.fromtimestamp(s['sunset'] + tz, tz=datetime.timezone.utc)
    print(f\"  Sunrise: {sr.strftime('%H:%M')}  Sunset: {ss.strftime('%H:%M')} (local)\")
print(f\"  Timezone offset: {tz}s\")
"

echo ""
echo "=== ~8h Forecast (cnt=3) ==="
FORECAST_URL="http://api.openweathermap.org/data/2.5/forecast?lat=${LAT}&lon=${LON}&units=metric&cnt=3&appid=${API_KEY}"
FORECAST=$(curl -s "$FORECAST_URL")
FORECAST_SIZE=$(echo -n "$FORECAST" | wc -c | tr -d ' ')
echo "Response size: ${FORECAST_SIZE} bytes"
if [ "$FORECAST_SIZE" -gt 4096 ]; then
    echo "WARNING: Response exceeds 4096 byte buffer!"
fi
echo "$FORECAST" | python3 -c "
import sys, json
d = json.load(sys.stdin)
items = d.get('list', [])
temps_min = []
temps_max = []
pops = []
for item in items:
    m = item.get('main', {})
    temps_min.append(m.get('temp_min', 999))
    temps_max.append(m.get('temp_max', -999))
    pops.append(item.get('pop', 0))
    print(f\"  {item.get('dt_txt','?')}: {m.get('temp_min')}-{m.get('temp_max')}C, pop={item.get('pop',0)*100:.0f}%\")
if temps_min:
    print(f\"  --- Daily summary ---\")
    print(f\"  Min: {min(temps_min)}C  Max: {max(temps_max)}C  Max POP: {max(pops)*100:.0f}%\")
"
