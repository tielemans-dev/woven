#import <PDFKit/PDFKit.h>

#include <cmath>
#include <cstring>

namespace {
bool HasEntry(CGPDFDictionaryRef dictionary, const char* key) {
  CGPDFObjectRef value;
  return dictionary && CGPDFDictionaryGetObject(dictionary, key, &value);
}

bool Restricted(PDFDocument* document) {
  if (document.isEncrypted || document.isLocked || !document.allowsCopying ||
      !document.allowsCommenting || !document.documentRef) {
    return true;
  }
  auto root = CGPDFDocumentGetCatalog(document.documentRef);
  CGPDFDictionaryRef names = nullptr;
  if (!root || HasEntry(root, "AcroForm") || HasEntry(root, "Perms") ||
      HasEntry(root, "OpenAction") || HasEntry(root, "AA")) {
    return true;
  }
  return CGPDFDictionaryGetDictionary(root, "Names", &names) &&
         (HasEntry(names, "JavaScript") || HasEntry(names, "EmbeddedFiles"));
}
}

extern "C" size_t host_pdf_copy(const uint8_t* input, size_t size,
                                const uint8_t* edits, size_t length,
                                uint8_t* out, size_t capacity) {
  @autoreleasepool {
    @try {
      if (!input || !size || !out || size > 16 * 1024 * 1024) return 0;
      PDFDocument* doc = [[PDFDocument alloc] initWithData:[NSData dataWithBytes:input length:size]];
      if (!doc || doc.pageCount == 0) return 0;
      if (Restricted(doc)) return 1;
      if (doc.pageCount > 300) return 2;
      NSMutableArray<NSString*>* pages = [NSMutableArray array];
      NSDictionary* notes = nil;
      if (length) {
        notes = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:edits length:length]
                                               options:0 error:nil];
        if (![notes isKindOfClass:[NSDictionary class]]) return 0;
      }
      NSUInteger total = 0;
      for (NSUInteger i = 0; i < doc.pageCount; i++) {
        @autoreleasepool {
          PDFPage* page = [doc pageAtIndex:i];
          if (!page || !page.pageRef || HasEntry(CGPDFPageGetDictionary(page.pageRef), "AA")) return 1;
          for (PDFAnnotation* item in page.annotations) {
            if ([item.type isEqualToString:@"Redact"] || [item.type isEqualToString:@"Widget"]) return 1;
          }
          if (!length) {
            NSString* text = page.string ?: @"";
            total += [text lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
            if (total > 2 * 1024 * 1024 || text.length > 64000) return 2;
            [pages addObject:text];
            continue;
          }
          NSString* message = notes[@(i).stringValue];
          if (!message) continue;
          if (![message isKindOfClass:[NSString class]] || message.length > 4096) return 0;
          CGRect box = [page boundsForBox:kPDFDisplayBoxCropBox];
          if (box.size.width < 40 || box.size.height < 40 ||
              !std::isfinite(CGRectGetMaxX(box)) || !std::isfinite(CGRectGetMaxY(box))) return 0;
          CGRect frame = CGRectMake(CGRectGetMaxX(box) - 32, CGRectGetMaxY(box) - 32, 24, 24);
          PDFAnnotation* note = [[PDFAnnotation alloc] initWithBounds:frame
                                                              forType:PDFAnnotationSubtypeText
                                                       withProperties:nil];
          note.contents = message;
          [page addAnnotation:note];
          if (![page.annotations containsObject:note]) return 0;
        }
      }
      NSData* result = length ? [doc dataRepresentation]
                              : [NSJSONSerialization dataWithJSONObject:pages options:0 error:nil];
      if (!result || result.length < 3) return 0;
      if (result.length > capacity) return 2;
      std::memcpy(out, result.bytes, result.length);
      return result.length;
    } @catch (NSException*) {
      return 0;
    }
  }
}
