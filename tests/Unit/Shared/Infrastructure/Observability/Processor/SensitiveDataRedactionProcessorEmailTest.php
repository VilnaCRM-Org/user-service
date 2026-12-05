<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Observability\Processor;

use App\Shared\Infrastructure\Observability\Processor\SensitiveDataRedactionProcessor;
use App\Tests\Unit\UnitTestCase;

final class SensitiveDataRedactionProcessorEmailTest extends UnitTestCase
{
    private SensitiveDataRedactionProcessor $processor;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->processor = new SensitiveDataRedactionProcessor();
    }

    public function testScrubsAnEmailAddressFromAMessage(): void
    {
        $email = $this->faker->email();

        $result = $this->processor->scrub('Duplicate key normalizedEmail: "' . $email . '"');

        self::assertSame('Duplicate key normalizedEmail: "[REDACTED_EMAIL]"', $result);
    }

    public function testScrubsAnEmailAddressFromANestedStringValue(): void
    {
        $result = $this->processor->redact([
            'error' => 'E11000 dup key: "' . $this->faker->email() . '" in users',
            'nested' => ['deep' => ['error' => 'mail to ' . $this->faker->email() . ' failed']],
        ]);

        self::assertSame('E11000 dup key: "[REDACTED_EMAIL]" in users', $result['error']);
        self::assertSame(
            ['deep' => ['error' => 'mail to [REDACTED_EMAIL] failed']],
            $result['nested']
        );
    }

    public function testScrubsEveryEmailAddressInOneString(): void
    {
        $text = $this->faker->email() . ' and ' . $this->faker->email() . ', '
            . $this->faker->email();

        self::assertSame(
            '[REDACTED_EMAIL] and [REDACTED_EMAIL], [REDACTED_EMAIL]',
            $this->processor->scrub($text)
        );
    }

    public function testScrubsAQuotedLocalPart(): void
    {
        $email = '"' . $this->faker->userName() . '"@' . $this->faker->domainName();

        self::assertSame(
            'sent to [REDACTED_EMAIL] now',
            $this->processor->scrub('sent to ' . $email . ' now')
        );
    }

    public function testScrubsALocalPartWithAnApostrophe(): void
    {
        $email = $this->faker->firstName() . "'" . $this->faker->lastName()
            . '@' . $this->faker->safeEmailDomain();

        self::assertSame(
            SensitiveDataRedactionProcessor::REDACTED_EMAIL,
            $this->processor->scrub($email)
        );
    }

    public function testKeepsStringsWithoutAnEmailAddress(): void
    {
        $text = 'user@localhost, @' . $this->faker->userName() . ', name@ and plain text';

        self::assertSame($text, $this->processor->scrub($text));
    }

    /**
     * @dataProvider emailVariantProvider
     */
    public function testScrubsInternationalizedAndLiteralDomains(string $address): void
    {
        $text = 'to ' . $address . ' failed';

        self::assertSame('to [REDACTED_EMAIL] failed', $this->processor->scrub($text));
    }

    /**
     * @return iterable<string, array{string}>
     */
    public static function emailVariantProvider(): iterable
    {
        foreach ([
            'idn domain' => 'user@bücher.de',
            'idn tld' => 'user@пример.рф',
            'idn local part' => 'пользователь@example.com',
            'punycode' => 'user@xn--bcher-kva.xn--p1ai',
            'ipv4 literal' => 'user@[127.0.0.1]',
            'ipv6 literal' => 'user@[IPv6:2001:db8::1]',
        ] as $name => $address) {
            yield $name => [$address];
        }
    }

    public function testKeepsInvalidUtf8BytesAroundAnAddress(): void
    {
        $text = "bad \xC3\x28 bytes " . $this->faker->email() . " \xFF end";

        self::assertSame(
            "bad \xC3\x28 bytes [REDACTED_EMAIL] \xFF end",
            $this->processor->scrub($text)
        );
    }

    public function testFailsClosedWhenTheMatcherCannotProcessTheString(): void
    {
        $text = $this->faker->email() . ' ' . $this->faker->sentence();
        $jit = ini_set('pcre.jit', '0');
        $limit = ini_set('pcre.backtrack_limit', '1');

        try {
            $result = $this->processor->scrub($text);
        } finally {
            ini_set('pcre.jit', (string) $jit);
            ini_set('pcre.backtrack_limit', (string) $limit);
        }

        self::assertSame(SensitiveDataRedactionProcessor::UNSCRUBBABLE, $result);
    }
}
