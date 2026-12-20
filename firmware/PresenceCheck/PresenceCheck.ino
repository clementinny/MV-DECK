// Bench diagnostic for one VL53L0X breakout directly connected to ESP32-WROOM.
// This only checks for an address acknowledgement. It does not identify a sensor.
#include <Arduino.h>
#include <Wire.h>

constexpr int kSda = 21;
constexpr int kScl = 22;
constexpr uint8_t kAddress = 0x29;
bool ready = false;
unsigned consecutive = 0;

void setup() {
  Serial.begin(115200);
  delay(800);
  ready = Wire.begin(kSda, kScl, 100000);
  Serial.println("MV-DECK P03 | WROOM | SDA 21 | SCL 22 | 100 kHz");
}

void loop() {
  if (!ready) {
    Serial.println("I2C unavailable. Check board selection and reset.");
    delay(2500);
    return;
  }
  Wire.beginTransmission(kAddress);
  const uint8_t status = Wire.endTransmission();
  if (status == 0) {
    ++consecutive;
    Serial.printf("0x29 ACK | Consecutive replies = %u.\n", consecutive);
    if (consecutive == 3) {
      Serial.println("Link present. Verify identity and ranging separately.");
    }
  } else {
    consecutive = 0;
    Serial.printf("0x29 not acknowledged | Wire status %u.\n", unsigned(status));
  }
  delay(1500);
}
