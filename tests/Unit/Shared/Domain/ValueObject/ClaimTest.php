<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Domain\ValueObject;

use App\Shared\Domain\ValueObject\Claim;
use App\Shared\Domain\ValueObject\ClaimResult;
use App\Tests\Unit\UnitTestCase;

final class ClaimTest extends UnitTestCase
{
    public function testAClaimedMessageCarriesItsToken(): void
    {
        $token = $this->faker->uuid();

        $claim = new Claim(ClaimResult::Claimed, $token);

        self::assertSame(ClaimResult::Claimed, $claim->result);
        self::assertSame($token, $claim->token);
    }

    public function testAMessageThatWasNotClaimedHasNoToken(): void
    {
        self::assertSame('', (new Claim(ClaimResult::Busy))->token);
    }
}
