#import <AVFoundation/AVFoundation.h>
#import <Cocoa/Cocoa.h>
#import <Speech/Speech.h>
#include "../host.h"

// Owned by the current Ask composer. Only the audio tap is off the main
// queue. An abandoned permission request cannot later open the microphone.
@interface WovenDictation : NSObject
@property(nonatomic) uint64_t session;
@property(nonatomic) WovenDictationEvent event;
@property(nonatomic, strong) AVAudioEngine* engine;
@property(nonatomic, strong) SFSpeechRecognizer* recognizer;
@property(nonatomic, strong) SFSpeechAudioBufferRecognitionRequest* request;
@property(nonatomic, strong) SFSpeechRecognitionTask* task;
@property(nonatomic, weak) NSWindow* owner;
@property(nonatomic) BOOL tapped;
@property(nonatomic) BOOL finishing;
- (void)start;
- (void)finish;
- (void)end:(uint8_t)event message:(NSString*)message;
@end

namespace {
WovenDictation* running = nil;
constexpr uint8_t kListening = 0;
constexpr uint8_t kWords = 1;
constexpr uint8_t kFinal = 2;
constexpr uint8_t kError = 3;
constexpr uint8_t kCancel = 4;
}  // namespace

@implementation WovenDictation
- (void)stopInput {
  if (_tapped) {
    _tapped = NO;
    [_engine.inputNode removeTapOnBus:0];
  }
  [_engine stop];
}

- (void)end:(uint8_t)event message:(NSString*)message {
  if (self != running) return;
  [NSNotificationCenter.defaultCenter removeObserver:self];
  [self stopInput];
  [_task cancel];
  _task = nil;
  _request = nil;
  _engine = nil;
  _recognizer = nil;
  WovenDictationEvent callback = self.event;
  uint64_t session = self.session;
  running = nil;
  callback(session, event, message.UTF8String ?: "");
}

- (void)resigned:(NSNotification*)note {
  if (NSThread.isMainThread) {
    [self end:kCancel message:nil];
  } else {
    dispatch_async(dispatch_get_main_queue(), ^{ [self end:kCancel message:nil]; });
  }
}

- (void)finish {
  if (self != running || self.finishing) return;
  if (!_tapped) {
    [self end:kCancel message:nil];
    return;
  }
  self.finishing = YES;
  [self stopInput];
  [_request endAudio];
  __weak WovenDictation* weak = self;
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 6 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
    [weak end:kError message:@"Dictation timed out. Your original draft is unchanged."];
  });
}

- (void)listen {
  if (self != running) return;
  if (!NSApp.active || !self.owner || self.owner != NSApp.keyWindow) {
    [self end:kCancel message:nil];
    return;
  }
  if (!_recognizer.supportsOnDeviceRecognition || !_recognizer.available) {
    [self end:kError message:@"On-device dictation is unavailable for this language. Check your Mac’s Dictation settings."];
    return;
  }
  __weak WovenDictation* weak = self;
  @try {
    _engine = [[AVAudioEngine alloc] init];
    AVAudioInputNode* input = _engine.inputNode;
    AVAudioFormat* format = [input outputFormatForBus:0];
    if (!format || !format.channelCount || format.sampleRate <= 0) {
      [self end:kError message:@"Choose an available microphone in System Settings."];
      return;
    }
    _request = [[SFSpeechAudioBufferRecognitionRequest alloc] init];
    _request.requiresOnDeviceRecognition = YES;
    _request.shouldReportPartialResults = YES;
    _request.taskHint = SFSpeechRecognitionTaskHintDictation;
    SFSpeechAudioBufferRecognitionRequest* source = _request;
    _task = [_recognizer recognitionTaskWithRequest:source
      resultHandler:^(SFSpeechRecognitionResult* result, NSError* error) {
        dispatch_async(dispatch_get_main_queue(), ^{
          WovenDictation* session = weak;
          if (!session || session != running) return;
          NSString* text = result.bestTranscription.formattedString;
          if (text.length > 8192) {
            [session end:kError message:@"This recording is too long. Try a shorter phrase."];
          } else if (result.final) {
            [session end:kFinal message:text];
          } else if (error) {
            [session end:kError message:@"Couldn’t transcribe that on this Mac. Try again."];
          } else if (text.length) {
            session.event(session.session, kWords, text.UTF8String);
          }
        });
      }];
    if (!_task) {
      [self end:kError message:@"On-device dictation could not start."];
      return;
    }
    [input installTapOnBus:0 bufferSize:1024 format:format
        block:^(AVAudioPCMBuffer* buffer, AVAudioTime* when) {
          [source appendAudioPCMBuffer:buffer];
        }];
    _tapped = YES;
    [_engine prepare];
    NSError* error = nil;
    if (![_engine startAndReturnError:&error]) {
      [self end:kError message:@"Couldn’t start recording. Check microphone access in System Settings."];
      return;
    }
    NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
    [center addObserver:self selector:@selector(resigned:) name:NSApplicationWillResignActiveNotification object:nil];
    [center addObserver:self selector:@selector(resigned:) name:NSWindowDidResignKeyNotification object:self.owner];
    [center addObserver:self selector:@selector(resigned:) name:AVAudioEngineConfigurationChangeNotification object:_engine];
    self.event(self.session, kListening, "");
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 55 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
      [weak finish];
    });
  } @catch (NSException* exception) {
    [self end:kError message:@"The microphone is unavailable. Try again after checking your input device."];
  }
}

- (void)start {
  self.owner = NSApp.keyWindow;
  _recognizer = [[SFSpeechRecognizer alloc] initWithLocale:NSLocale.currentLocale];
  if (!_recognizer.supportsOnDeviceRecognition) {
    [self end:kError message:@"This Mac needs an installed on-device speech language for dictation."];
    return;
  }
  __weak WovenDictation* weak = self;
  [SFSpeechRecognizer requestAuthorization:^(SFSpeechRecognizerAuthorizationStatus status) {
    dispatch_async(dispatch_get_main_queue(), ^{
      WovenDictation* session = weak;
      if (!session || session != running) return;
      if (status != SFSpeechRecognizerAuthorizationStatusAuthorized) {
        [session end:kError message:@"Allow Speech Recognition in System Settings to dictate."];
        return;
      }
      [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL granted) {
        dispatch_async(dispatch_get_main_queue(), ^{
          WovenDictation* active = weak;
          if (!active || active != running) return;
          if (granted) {
            [active listen];
          } else {
            [active end:kError message:@"Allow Microphone in System Settings to dictate."];
          }
        });
      }];
    });
  }];
}
@end

bool host_dictation_start(uint64_t session, WovenDictationEvent callback) {
  if (!session || !callback || running || !NSThread.isMainThread || !NSApp.active ||
      !NSApp.keyWindow || getenv("HEADLESS_STAGE_DISPLAY") || getenv("BROWSER_DRIVE") ||
      getenv("BROWSER_CHECK")) {
    return false;
  }
  WovenDictation* recorder = [[WovenDictation alloc] init];
  running = recorder;
  recorder.session = session;
  recorder.event = callback;
  [recorder start];
  return true;
}

void host_dictation_end(uint64_t session, bool commit) {
  if (!NSThread.isMainThread || !running || running.session != session) return;
  if (commit) {
    [running finish];
  } else {
    [running end:kCancel message:nil];
  }
}
