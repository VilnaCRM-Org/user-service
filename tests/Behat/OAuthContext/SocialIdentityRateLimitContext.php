<?php

declare(strict_types=1);

namespace App\Tests\Behat\OAuthContext;

use App\Tests\Behat\UserContext\RateLimiterTestHelper;
use App\Tests\Behat\UserContext\UserOperationsState;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\UserRepositoryInterface;
use Behat\Behat\Context\Context;
use PHPUnit\Framework\Assert;
use Symfony\Component\RateLimiter\RateLimiterFactory;

/**
 * Pre-consumes the per-user social link and unlink rate limiters.
 */
final readonly class SocialIdentityRateLimitContext implements Context
{
    public function __construct(
        private UserOperationsState $state,
        private UserRepositoryInterface $users,
        private RateLimiterTestHelper $rateLimiterTestHelper,
        private RateLimiterFactory $socialLinkStartLimiter,
        private RateLimiterFactory $socialUnlinkLimiter,
    ) {
    }

    /**
     * @Given :count social link start requests have been sent within 1 minute
     */
    public function socialLinkStartRequestsHaveBeenSent(int $count): void
    {
        $this->rateLimiterTestHelper->consume(
            $this->socialLinkStartLimiter,
            $this->rateLimiterTestHelper->buildUserKey($this->currentUserId()),
            $count
        );
    }

    /**
     * @Given :count social unlink requests have been sent within 1 minute
     */
    public function socialUnlinkRequestsHaveBeenSent(int $count): void
    {
        $this->rateLimiterTestHelper->consume(
            $this->socialUnlinkLimiter,
            $this->rateLimiterTestHelper->buildUserKey($this->currentUserId()),
            $count
        );
    }

    private function currentUserId(): string
    {
        $email = $this->state->currentUserEmail;
        Assert::assertIsString($email);
        $user = $this->users->findByEmail($email);
        Assert::assertInstanceOf(User::class, $user);

        return $user->getId();
    }
}
