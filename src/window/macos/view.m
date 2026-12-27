static BOOL utf16Boundary(NSString *text, NSUInteger index) {
    if (!index || index == text.length) return YES;
    return !(CFStringIsSurrogateHighCharacter([text characterAtIndex:index - 1]) &&
             CFStringIsSurrogateLowCharacter([text characterAtIndex:index]));
}

@implementation GfxView
- (BOOL)isFlipped { return YES; }
- (BOOL)acceptsFirstResponder { return YES; }
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (void)paint { self.owner.repaint=NO; [self.owner emit:(GfxEvent){.kind=2}]; }
- (void)drawRect:(NSRect)dirty { [self paint]; }
- (void)viewDidEndLiveResize { self.owner.repaint=YES; [self setNeedsDisplay:YES]; }
- (void)updateTrackingAreas {
    if(self.tracking) [self removeTrackingArea:self.tracking];
    self.tracking=[[NSTrackingArea alloc] initWithRect:NSZeroRect options:NSTrackingMouseMoved|NSTrackingMouseEnteredAndExited|NSTrackingActiveAlways|NSTrackingInVisibleRect owner:self userInfo:nil];
    [self addTrackingArea:self.tracking]; [super updateTrackingAreas];
}
- (NSPoint)point:(NSEvent *)e {
    // The framework wants top-left view coordinates in physical pixels. Backing
    // point conversion also applies the layer coordinate transform, which inverts
    // Y for our flipped view backed by CAMetalLayer. Scale the local point only.
    NSPoint local = [self convertPoint:e.locationInWindow fromView:nil];
    double scale = self.window.backingScaleFactor;
    return NSMakePoint(local.x * scale, local.y * scale);
}
- (void)mouseMoved:(NSEvent *)e { NSPoint p=[self point:e]; [self.owner emit:(GfxEvent){.kind=7,.x=p.x,.y=p.y,.flags=e.modifierFlags}]; }
- (void)mouseDragged:(NSEvent *)e { [self mouseMoved:e]; }
- (void)rightMouseDragged:(NSEvent *)e { [self mouseMoved:e]; }
- (void)otherMouseDragged:(NSEvent *)e { [self mouseMoved:e]; }
- (void)mouseEntered:(NSEvent *)e { [self mouseMoved:e]; }
// Exit carries real coordinates too. A fabricated distant point teleported captured drags and
// drove auto-scroll at its maximum before the next native movement arrived.
- (void)mouseExited:(NSEvent *)e { [self mouseMoved:e]; }
- (void)button:(NSEvent *)e down:(BOOL)down { NSPoint p=[self point:e]; [self.owner emit:(GfxEvent){.kind=8,.code=(uint32_t)e.buttonNumber,.flags=e.modifierFlags,.x=p.x,.y=p.y,.a=down}]; }
- (void)mouseDown:(NSEvent *)e { self.owner.lastMouseDown=e; [self button:e down:YES]; }
- (void)mouseUp:(NSEvent *)e { [self button:e down:NO]; }
- (void)rightMouseDown:(NSEvent *)e { [self button:e down:YES]; }
- (void)rightMouseUp:(NSEvent *)e { [self button:e down:NO]; }
- (void)otherMouseDown:(NSEvent *)e { [self button:e down:YES]; }
- (void)otherMouseUp:(NSEvent *)e { [self button:e down:NO]; }
- (void)scrollWheel:(NSEvent *)e {
    // AppKit's precise deltas are logical points already, not backing pixels.
    double unit=e.hasPreciseScrollingDeltas?40.0:1.0;
    [self.owner emit:(GfxEvent){.kind=9,.flags=e.modifierFlags,.x=e.scrollingDeltaX/unit,.y=e.scrollingDeltaY/unit}];
}
- (void)flagsChanged:(NSEvent *)e { [self.owner emit:(GfxEvent){.kind=10,.code=e.keyCode,.flags=e.modifierFlags}]; }
- (void)key:(NSEvent *)e down:(BOOL)down {
    NSString *text=e.charactersIgnoringModifiers ?: @"";
    [self.owner emit:withText((GfxEvent){.kind=11,.code=e.keyCode,.flags=e.modifierFlags,.a=down,.b=e.isARepeat},text)];
}
- (void)keyDown:(NSEvent *)e {
    BOOL shortcut=(e.modifierFlags&(NSEventModifierFlagCommand|NSEventModifierFlagControl))!=0;
    // Candidate navigation/confirmation belongs to the input method, not the
    // editor's ordinary arrow/Enter handlers while composition is active.
    if(!self.hasMarkedText || shortcut) [self key:e down:YES];
    if(self.imeAllowed && !shortcut) [self interpretKeyEvents:@[e]];
}
- (void)keyUp:(NSEvent *)e { [self key:e down:NO]; }
- (void)doCommandBySelector:(SEL)selector {} // Non-text keys were delivered as keyboard events.
- (NSTextInputContext *)inputContext { return self.imeAllowed ? super.inputContext : nil; }
- (BOOL)hasMarkedText { return self.marked.length>0; }
- (NSRange)markedRange { return self.hasMarkedText ? NSMakeRange(0,self.marked.length) : NSMakeRange(NSNotFound,0); }
- (NSRange)selectedRange { return self.selection; }
- (NSArray<NSAttributedStringKey> *)validAttributesForMarkedText { return @[]; }
- (void)setMarkedText:(id)value selectedRange:(NSRange)range replacementRange:(NSRange)replacement {
    NSString *text=[value isKindOfClass:NSAttributedString.class]?[value string]:value;
    // Reject invalid input before changing native composition. Clamping hid overflow and split
    // surrogate pairs; encoding a half-surrogate prefix could fabricate a zero-byte caret.
    if (range.location > text.length || range.length > text.length - range.location ||
        !utf16Boundary(text, range.location) || !utf16Boundary(text, NSMaxRange(range))) {
        NSString *message = [NSString stringWithFormat:@"AppKit marked-text selection {%lu, %lu} is outside UTF-16 scalar boundaries of %lu units",
            (unsigned long)range.location, (unsigned long)range.length, (unsigned long)text.length];
        [self.owner emit:withText((GfxEvent){.kind=15},message)];
        return;
    }
    uint64_t a=[[text substringToIndex:range.location] lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
    uint64_t b=[[text substringToIndex:NSMaxRange(range)] lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
    self.marked=[[NSMutableAttributedString alloc] initWithString:text]; self.selection=range;
    [self.owner emit:withText((GfxEvent){.kind=12,.a=a,.b=b},text)];
}
- (void)unmarkText { [self.marked deleteCharactersInRange:NSMakeRange(0,self.marked.length)]; self.selection=NSMakeRange(0,0); [self.owner emit:withText((GfxEvent){.kind=12},@"")]; }
- (void)cancelComposition { [[super inputContext] discardMarkedText]; [self unmarkText]; }
- (void)insertText:(id)value replacementRange:(NSRange)range {
    NSString *text=[value isKindOfClass:NSAttributedString.class]?[value string]:value;
    [self.marked deleteCharactersInRange:NSMakeRange(0,self.marked.length)];
    self.selection=NSMakeRange(0,0);
    [self.owner emit:withText((GfxEvent){.kind=13},text)];
}
- (NSAttributedString *)attributedSubstringForProposedRange:(NSRange)range actualRange:(NSRangePointer)actual { if(actual)*actual=NSMakeRange(NSNotFound,0); return nil; }
- (NSUInteger)characterIndexForPoint:(NSPoint)p { return NSNotFound; }
- (NSRect)firstRectForCharacterRange:(NSRange)range actualRange:(NSRangePointer)actual {
    if(actual)*actual=range; return [self.window convertRectToScreen:[self convertRect:self.caret toView:nil]];
}
@end
