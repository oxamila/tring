// ESP32 / ESP32-C3 / Pi Pico / Arduino status light for tring.
//
// Protocol: tring writes one line per state change on the USB serial port at 115200 baud:
//   STATE:working\n  STATE:waiting\n  STATE:done\n  STATE:error\n
//
// Wire:  ESP32 + any WS2812/NeoPixel on GPIO 4 (change LED_PIN), or swap the LED block for
//        three plain LEDs / a buzzer. No libraries beyond the Arduino core + Adafruit_NeoPixel.
//
// tring side:
//   [[rule]]
//   on = "*"
//   do = ["serial:auto:STATE:{state}\n"]

#include <Adafruit_NeoPixel.h>

#define LED_PIN 4
#define LED_COUNT 1
#define BRIGHTNESS 60

Adafruit_NeoPixel pixel(LED_COUNT, LED_PIN, NEO_GRB + NEO_KHZ800);

enum Mode { IDLE, WORKING, WAITING, DONE, ERROR };
Mode mode = IDLE;
unsigned long lastBlink = 0;
bool blinkOn = false;
uint8_t pulse = 0;

void setColor(uint8_t r, uint8_t g, uint8_t b) {
  pixel.setPixelColor(0, pixel.Color(r, g, b));
  pixel.show();
}

void setup() {
  Serial.begin(115200);
  pixel.begin();
  pixel.setBrightness(BRIGHTNESS);
  setColor(0, 0, 0);
}

void loop() {
  // Read lines without blocking the animation.
  static String line;
  while (Serial.available()) {
    char c = (char)Serial.read();
    if (c == '\n' || c == '\r') {
      line.trim();
      if (line.startsWith("STATE:")) applyState(line.substring(6));
      line = "";
    } else if (line.length() < 64) {
      line += c;
    }
  }

  unsigned long now = millis();
  switch (mode) {
    case WORKING:  // slow blue breathing
      pulse = (uint8_t)((sin(now / 600.0) + 1.0) * 40.0);
      setColor(0, 0, pulse * 2);
      break;
    case WAITING:  // fast amber blink
      if (now - lastBlink > 350) { lastBlink = now; blinkOn = !blinkOn; }
      setColor(blinkOn ? 90 : 0, blinkOn ? 55 : 0, 0);
      break;
    case DONE:   setColor(0, 90, 0); break;
    case ERROR:  setColor(120, 0, 0); break;
    case IDLE:   setColor(0, 0, 0); break;
  }
  delay(20);
}

void applyState(const String &s) {
  if (s == "working")      mode = WORKING;
  else if (s == "waiting") mode = WAITING;
  else if (s == "done")    mode = DONE;
  else if (s == "error")   mode = ERROR;
  else                     mode = IDLE;
  Serial.print("ACK:");
  Serial.println(s);
}
