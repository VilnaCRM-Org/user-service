<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Validator;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Validator\PasskeyRpIdValidator;
use function file_put_contents;

use InvalidArgumentException;
use function sys_get_temp_dir;
use function tempnam;
use function unlink;

final class PasskeyRpIdValidatorRulesTest extends UnitTestCase
{
    private string $listPath;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->listPath = (string) tempnam(sys_get_temp_dir(), 'psl');
    }

    #[\Override]
    protected function tearDown(): void
    {
        unlink($this->listPath);

        parent::tearDown();
    }

    public function testListWithoutWildcardRulesDoesNotRejectRegistrableDomain(): void
    {
        $this->writeList("// comment\ncom\n");

        $this->assertAccepted('example.com');
    }

    public function testListWithOnlyWildcardAndExceptionRulesAcceptsRegistrableDomain(): void
    {
        $this->writeList("*.wild.test\n!ok.wild.test\n");

        $this->assertAccepted('shop.example.test');
    }

    public function testListWithOnlyExactRulesAcceptsRegistrableDomain(): void
    {
        $this->writeList("co.test\n");

        $this->assertAccepted('shop.example.test');
    }

    public function testExactRuleRejectsPublicSuffix(): void
    {
        $this->writeList("co.test\n");

        $this->assertRejected('co.test');
    }

    public function testExactRuleDoesNotRejectRegistrableDomainBelowIt(): void
    {
        $this->writeList("co.test\n");

        $this->assertAccepted('shop.co.test');
    }

    public function testWildcardRuleRejectsAnyDirectChildLabel(): void
    {
        $this->writeList("*.wild.test\n");

        $this->assertRejected('child.wild.test');
    }

    public function testWildcardRuleOnlyMatchesTheRemainderAfterTheFirstLabel(): void
    {
        $this->writeList("*.b.test\n");

        $this->assertAccepted('deep.a.b.test');
        $this->assertRejected('a.b.test');
    }

    public function testExceptionRuleAllowsHostCoveredByWildcard(): void
    {
        $this->writeList("*.wild.test\n!ok.wild.test\n");

        $this->assertAccepted('ok.wild.test');
    }

    public function testExceptionRuleDoesNotRegisterItselfAsExactRule(): void
    {
        $this->writeList("!www.ck\n");

        $this->assertAccepted('!www.ck');
    }

    public function testWildcardRuleDoesNotRegisterItselfAsExactRule(): void
    {
        $this->writeList("*.wild.test\n!*.wild.test\n");

        $this->assertAccepted('*.wild.test');
    }

    public function testRuleHostsAreCaseInsensitive(): void
    {
        $this->writeList("CO.TEST\n");

        $this->assertRejected('Co.Test');
    }

    private function writeList(string $contents): void
    {
        file_put_contents($this->listPath, $contents);
    }

    private function assertAccepted(string $rpId): void
    {
        (new PasskeyRpIdValidator())->assertProductionHostName($rpId, 'prod', $this->listPath);

        $this->addToAssertionCount(1);
    }

    private function assertRejected(string $rpId): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage(
            'Production passkey relying party ID must be a public host name.'
        );

        (new PasskeyRpIdValidator())->assertProductionHostName($rpId, 'prod', $this->listPath);
    }
}
